"""Personal native-account supervisor. Credentials belong exclusively to each CLI."""
from __future__ import annotations

import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import queue
import re
import shutil
import sqlite3
import subprocess
import sys
import threading
import time
import uuid

PROVIDERS = ('claude', 'codex')
# `api_key`: the user's own paid API key, used only when they turned the reserve on.
AUTH_MODES = ('subscription', 'api_key')
API_KEY_ENV = {'claude': 'ANTHROPIC_API_KEY', 'codex': 'CODEX_API_KEY'}
CONTINUE = ('Continue the interrupted task from the persisted conversation. First inspect the '
            'current workspace and completed tool results. Do not repeat completed actions or '
            'restart the original task. If an action outcome is uncertain, verify it before proceeding.')
MAX_OUTPUT = 512_000


def private_dir(path: Path):
    path.mkdir(parents=True, mode=0o700, exist_ok=True)
    if os.name == 'nt':
        # A profile can contain native OAuth credentials: remove inherited broad grants.
        import csv
        identity = subprocess.run(['whoami', '/user', '/fo', 'csv', '/nh'],
            capture_output=True, text=True, check=True, timeout=10,
            creationflags=subprocess.CREATE_NO_WINDOW)
        sid = next(csv.reader([identity.stdout.strip()]))[1]
        subprocess.run(['icacls', str(path), '/reset'],
            check=True, capture_output=True, timeout=10,
            creationflags=subprocess.CREATE_NO_WINDOW)
        subprocess.run(['icacls', str(path), '/inheritance:r', '/grant:r',
            f'*{sid}:(OI)(CI)F', '*S-1-5-18:(OI)(CI)F'],
            check=True, capture_output=True, timeout=10,
            creationflags=subprocess.CREATE_NO_WINDOW)
    else:
        path.chmod(0o700)


def safe_text(text: str) -> str:
    text = re.sub(r'(?i)(bearer\s+)[\w.\-]+', r'\1[REDACTED]', text)
    return re.sub(r'\bsk-[A-Za-z0-9_\-]{12,}', '[REDACTED]', text)


class Store:
    def __init__(self, root: Path | str | None = None):
        self.root = Path(root or os.environ.get('AGENTES_MANAGER_HOME') or
            (Path(os.environ.get('LOCALAPPDATA', Path.home() / '.local/share')) /
             'AGENTES-MANEGER' / 'data')).resolve()
        if self.root.exists() and any(self.root.iterdir()) and not (self.root / 'manager.sqlite3').is_file():
            raise ValueError('O diretório de dados deve estar vazio ou pertencer ao AGENTES MANEGER')
        private_dir(self.root)
        with self.db() as db:
            db.executescript('''
                CREATE TABLE IF NOT EXISTS profiles (
                    id TEXT PRIMARY KEY, provider TEXT NOT NULL, label TEXT NOT NULL,
                    home TEXT NOT NULL UNIQUE, enabled INTEGER NOT NULL DEFAULT 1,
                    depleted INTEGER NOT NULL DEFAULT 0);
                CREATE TABLE IF NOT EXISTS jobs (
                    id TEXT PRIMARY KEY, provider TEXT NOT NULL, model TEXT NOT NULL,
                    cwd TEXT NOT NULL, prompt TEXT NOT NULL, status TEXT NOT NULL,
                    profile_id TEXT, session_id TEXT, output TEXT NOT NULL DEFAULT '',
                    cancel INTEGER NOT NULL DEFAULT 0, created REAL NOT NULL);
                CREATE TABLE IF NOT EXISTS events (
                    job_id TEXT NOT NULL, kind TEXT NOT NULL, message TEXT NOT NULL,
                    created REAL NOT NULL);
            ''')
            columns = {row[1] for row in db.execute('PRAGMA table_info(jobs)')}
            if 'edits' not in columns:
                # Tasks from the orchestration may let Claude Code edit files in their own worktree.
                db.execute('ALTER TABLE jobs ADD COLUMN edits INTEGER NOT NULL DEFAULT 0')
            # Quota pause/resume (orchestration): when the subscription limit renews, which
            # conversation to continue and whether the job runs on the user's paid API key.
            for column, ddl in (('quota_resets_at', 'REAL'), ('resume_session', 'TEXT'),
                    ('resume_profile', 'TEXT'),
                    ('auth_mode', "TEXT NOT NULL DEFAULT 'subscription'")):
                if column not in columns:
                    db.execute(f'ALTER TABLE jobs ADD COLUMN {column} {ddl}')
            # One active account per service: deactivate extra profiles left by older versions.
            db.execute('''UPDATE profiles SET enabled=0 WHERE enabled=1 AND rowid NOT IN (
                SELECT MIN(rowid) FROM profiles WHERE enabled=1 GROUP BY provider)''')

    @contextmanager
    def db(self):
        db = sqlite3.connect(self.root / 'manager.sqlite3', timeout=10)
        db.row_factory = sqlite3.Row
        try:
            with db:
                yield db
        finally:
            db.close()

    def profiles(self, provider=None):
        with self.db() as db:
            return [dict(row) for row in db.execute(
                'SELECT * FROM profiles WHERE (? IS NULL OR provider=?) ORDER BY rowid',
                (provider, provider))]

    def profile(self, pid):
        with self.db() as db:
            row = db.execute('SELECT * FROM profiles WHERE id=?', (pid,)).fetchone()
            if row is None:
                raise ValueError('Perfil inexistente')
            return dict(row)

    def add_profile(self, provider, label):
        if not isinstance(label, str):
            raise ValueError('Informe um nome de perfil válido')
        label = str(label).strip()
        if provider not in PROVIDERS or not label or len(label) > 80:
            raise ValueError('Informe um serviço válido e um nome de até 80 caracteres')
        pid = uuid.uuid4().hex
        home = self.root / 'profiles' / pid
        private_dir(home)
        if provider == 'codex':
            (home / 'config.toml').write_text('model_provider = "openai"\n'
                'cli_auth_credentials_store = "file"\n', encoding='utf-8')
        with self.db() as db:
            active = db.execute('SELECT 1 FROM profiles WHERE provider=? AND enabled=1',
                (provider,)).fetchone()
            db.execute('INSERT INTO profiles(id,provider,label,home,enabled) VALUES(?,?,?,?,?)',
                (pid, provider, label, str(home), active is None))
        return self.profile(pid)

    def update_profile(self, pid, *, enabled=None):
        profile = self.profile(pid)
        if enabled is None:
            return
        with self.db() as db:
            if enabled:
                # Activating an account deactivates the others of the same service.
                db.execute('UPDATE profiles SET enabled=0 WHERE provider=? AND id<>?',
                    (profile['provider'], pid))
            db.execute('UPDATE profiles SET enabled=? WHERE id=?', (bool(enabled), pid))

    def active_profile(self, provider):
        active = [p for p in self.profiles(provider) if p['enabled']]
        return active[0] if active else None

    def create_job(self, provider, model, cwd, prompt, edits=False, resume_session=None,
                   resume_profile=None, auth_mode='subscription'):
        if not isinstance(cwd, str) or not cwd.strip() or not Path(cwd).is_absolute():
            raise ValueError('Selecione uma pasta de trabalho existente pelo caminho absoluto')
        path = Path(cwd).resolve()
        if provider not in PROVIDERS or not path.is_dir():
            raise ValueError('Selecione um serviço e uma pasta existente')
        if not isinstance(model, str) or not re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9._:/-]{0,119}', model):
            raise ValueError('Informe o identificador exato do modelo nativo')
        if not isinstance(prompt, str) or not prompt.strip() or len(prompt) > 100_000:
            raise ValueError('Informe uma tarefa de até 100.000 caracteres')
        if auth_mode not in AUTH_MODES:
            raise ValueError('Modo de autenticação inválido')
        if resume_session is not None and not valid_session(resume_session):
            raise ValueError('Sessão de retomada inválida')
        if resume_profile is not None and not re.fullmatch(r'[0-9a-f]{32}', str(resume_profile)):
            raise ValueError('Conta de retomada inválida')
        jid = uuid.uuid4().hex
        with self.db() as db:
            db.execute('INSERT INTO jobs(id,provider,model,cwd,prompt,status,created,edits,'
                'resume_session,resume_profile,auth_mode) VALUES(?,?,?,?,?,?,?,?,?,?,?)',
                (jid, provider, model, str(path), prompt, 'queued', time.time(),
                1 if edits is True else 0, resume_session, resume_profile, auth_mode))
        return self.job(jid)

    def job(self, jid):
        with self.db() as db:
            row = db.execute('SELECT * FROM jobs WHERE id=?', (jid,)).fetchone()
            if row is None:
                raise ValueError('Tarefa inexistente')
            return dict(row)

    def jobs(self):
        with self.db() as db:
            return [dict(r) for r in db.execute('SELECT * FROM jobs ORDER BY created DESC LIMIT 30')]

    def update_job(self, jid, **fields):
        allowed = {'status', 'profile_id', 'session_id', 'cancel', 'quota_resets_at'}
        if not fields or not set(fields) <= allowed:
            raise ValueError('Campos de tarefa inválidos')
        with self.db() as db:
            db.execute('UPDATE jobs SET ' + ','.join(f'{k}=?' for k in fields) + ' WHERE id=?',
                (*fields.values(), jid))

    def log(self, jid, kind, text):
        text = safe_text(str(text))[:32_000]
        with self.db() as db:
            db.execute('INSERT INTO events VALUES(?,?,?,?)', (jid, kind, text, time.time()))
            db.execute('UPDATE jobs SET output=substr(output || ?, -?) WHERE id=?',
                (f'[{kind}] {text}\n', MAX_OUTPUT, jid))
            db.execute('DELETE FROM events WHERE job_id=? AND rowid NOT IN '
                '(SELECT rowid FROM events WHERE job_id=? ORDER BY rowid DESC LIMIT 1000)', (jid, jid))

    def events(self, jid, kind):
        with self.db() as db:
            return [dict(r) for r in db.execute('SELECT * FROM events WHERE job_id=? AND kind=?', (jid, kind))]

    def cancel(self, jid):
        self.update_job(jid, cancel=True)

    def reconcile(self):
        try:
            with worker_lock(self.root):
                # No worker owns the lock: an old running status cannot mean a live task.
                with self.db() as db:
                    rows = db.execute("SELECT id FROM jobs WHERE status='running'").fetchall()
                    db.execute("UPDATE jobs SET status='failed' WHERE status='running'")
                for row in rows:
                    self.log(row['id'], 'error', 'Supervisor anterior foi interrompido. Retomada automática não executada.')
        except OSError:
            pass  # A worker really is active; leave its state alone.


def native_env(profile, parent=None, api_key=None):
    env = dict(os.environ if parent is None else parent)
    for name in list(env):
        upper = name.upper()
        if (upper.startswith(('OPENAI_', 'ANTHROPIC_', 'CLAUDE_', 'CODEX_', 'CHATGPT_'))
                or upper == 'CLAUDECODE'):
            env.pop(name)
    # Set only the corresponding native home; no API gateway or credential injection.
    env['CODEX_HOME' if profile['provider'] == 'codex' else 'CLAUDE_CONFIG_DIR'] = profile['home']
    if api_key:
        # Only for the reserve the user turned on: their own key, official endpoint, own home.
        env[API_KEY_ENV[profile['provider']]] = api_key
    return env


def find_cli(provider):
    if provider not in PROVIDERS:
        raise ValueError('Serviço desconhecido')
    name = provider + ('.exe' if os.name == 'nt' else '')
    candidates = [Path.home() / '.local/bin' / name]
    if os.name == 'nt':
        candidates += [Path(os.environ.get('LOCALAPPDATA', '')) /
            'Programs/OpenAI/Codex/bin/codex.exe'] if provider == 'codex' else []
    found = shutil.which(name)
    if not found and os.name == 'nt':
        # npm installs claude/codex as .cmd shims; which() honours PATHEXT without the suffix.
        found = shutil.which(provider)
    if found:
        candidates.insert(0, Path(found))
    for candidate in candidates:
        if candidate.is_file():
            return [str(candidate.resolve())]
    raise FileNotFoundError(f'CLI oficial {provider} não encontrado. Instale-o antes de continuar.')


def run_args(provider, model, prompt, session_id, edits=False):
    if provider == 'codex':
        # Defaults stay sandboxed. An unavailable approval fails instead of bypassing it.
        args = ['--no-daemon', '-a', 'never', '-s', 'workspace-write',
            '-c', 'model_provider="openai"', 'exec']
        if session_id:
            args += ['resume', '--json', '--model', model, '--skip-git-repo-check', session_id, '-']
        else:
            args += ['--json', '--model', model, '--skip-git-repo-check', '-']
        return args
    args = ['--print', '--verbose', '--output-format', 'stream-json', '--model', model]
    if edits:
        # Only file edits inside the working directory are pre-approved; shell commands still
        # follow the normal permission rules (no bypass).
        args += ['--permission-mode', 'acceptEdits']
    if session_id:
        args += ['--resume', session_id]
    return args


def validate_native_routes(profile, cwd, api_mode=False):
    """Fail closed if settings would silently replace the subscription provider.

    In `api_mode` (the paid-key reserve) the key itself is expected; only a redirected
    endpoint or another provider is refused."""
    if profile['provider'] == 'claude':
        files = [Path(profile['home']) / 'settings.json']
        project = Path(cwd)
        for parent in (project, *project.parents):
            files.extend([parent / '.claude/settings.json', parent / '.claude/settings.local.json'])
            if (parent / '.git').exists():
                break
        for path in files:
            if not path.is_file():
                continue
            if path.stat().st_size > 1_000_000:
                raise ValueError('Configuração do provedor excede 1 MB')
            data = json.loads(path.read_text(encoding='utf-8-sig'))
            env = data.get('env', {})
            if not isinstance(env, dict):
                raise ValueError('Configuração do provedor inválida')
            endpoint = env.get('ANTHROPIC_BASE_URL', 'https://api.anthropic.com')
            alternate = bool(data.get('apiKeyHelper') or
                (data.get('forceLoginMethod') == 'console' and not api_mode))
            alternate |= any(env.get(key) for key in ('ANTHROPIC_API_KEY', 'ANTHROPIC_AUTH_TOKEN', 'CLAUDE_CODE_OAUTH_TOKEN'))
            alternate |= any(str(env.get(key, '')).lower() not in ('', '0', 'false') for key in (
                'CLAUDE_CODE_USE_BEDROCK', 'CLAUDE_CODE_USE_VERTEX', 'CLAUDE_CODE_USE_FOUNDRY'))
            if endpoint.rstrip('/') != 'https://api.anthropic.com' or alternate:
                raise ValueError('Configurações do projeto/perfil substituem o provedor ou login nativo. '
                    'Revise essas configurações antes de executar; nenhuma conta foi trocada.')
    else:
        import tomllib
        config = Path(profile['home']) / 'config.toml'
        data = tomllib.loads(config.read_text(encoding='utf-8'))
        provider = data.get('model_providers', {}).get('openai', {})
        if (provider.get('base_url', 'https://api.openai.com/v1').rstrip('/') != 'https://api.openai.com/v1'
                or data.get('openai_base_url') or data.get('chatgpt_base_url')):
            raise ValueError('Configuração do perfil substitui o provedor nativo OpenAI. Revise antes de executar.')


def quota_exhausted(provider, event):
    typ = event.get('type')
    if provider == 'codex' and typ in ('turn.failed', 'error'):
        error = event.get('error', event)
        if not isinstance(error, dict):
            return False
        msg = str(error.get('message', '')).lower()
        return bool(re.match(r"^(?:you(?:'|’)ve hit your usage limit|you have hit your usage limit|"
            r'usage limit (?:has been )?reached|usage_limit_reached\b)', msg))
    if provider == 'claude':
        # assistant.error is generated by the native CLI, never inspect model/tool text.
        if typ == 'assistant' and event.get('error') == 'rate_limit':
            content = event.get('message', {}).get('content', [])
            text = ' '.join(str(b.get('text', '')) for b in content if isinstance(b, dict)).lower()
            return bool(re.match(r"^(?:you(?:'|’)ve hit your (?:usage )?limit|"
                r'you have hit your (?:usage )?limit|weekly limit reached)\b', text))
        if typ == 'rate_limit_event':
            info = event.get('rate_limit_info', {})
            return (isinstance(info, dict) and info.get('status') == 'rejected'
                and info.get('rateLimitType') in ('five_hour', 'seven_day', 'seven_day_sonnet', 'seven_day_opus'))
    return False


def quota_reset_at(provider, event, now=None):
    """Epoch seconds at which the exhausted limit renews, when the native client says so."""
    now = time.time() if now is None else now
    def plausible(value):
        try:
            value = float(value)
        except (TypeError, ValueError):
            return None
        if value > 1e12:  # milliseconds
            value /= 1000
        return value if now - 60 < value < now + 31 * 86400 else None
    if provider == 'claude' and event.get('type') == 'rate_limit_event':
        info = event.get('rate_limit_info', {})
        if isinstance(info, dict):
            return plausible(info.get('resetsAt'))
        return None
    if provider == 'codex' and event.get('type') in ('turn.failed', 'error'):
        error = event.get('error', event)
        if not isinstance(error, dict):
            return None
        for key in ('resets_at', 'reset_at'):
            if error.get(key) is not None:
                return plausible(error.get(key))
        for key in ('resets_in_seconds', 'reset_in_seconds'):
            if error.get(key) is not None:
                try:
                    return plausible(now + float(error.get(key)))
                except (TypeError, ValueError):
                    return None
        msg = str(error.get('message', '')).lower()
        match = re.search(r'try again in\s+(?:(\d+)\s*days?)?[\s,]*(?:(\d+)\s*hours?)?[\s,]*'
            r'(?:and\s+)?(?:(\d+)\s*min(?:ute)?s?)?', msg)
        if match and any(match.groups()):
            d, h, mi = (int(x or 0) for x in match.groups())
            return plausible(now + d * 86400 + h * 3600 + mi * 60)
    return None


def valid_session(sid):
    try:
        return str(uuid.UUID(str(sid))) == sid
    except (ValueError, TypeError, AttributeError):
        return False


@contextmanager
def worker_lock(root):
    stream = (Path(root) / 'worker.lock').open('a+b')
    acquired = False
    try:
        if os.name == 'nt':
            import msvcrt
            stream.seek(0)
            if stream.read(1) == b'':
                stream.write(b'0')
                stream.flush()
            stream.seek(0)
            msvcrt.locking(stream.fileno(), msvcrt.LK_NBLCK, 1)
        else:
            import fcntl
            fcntl.flock(stream.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        acquired = True
        yield
    finally:
        if acquired:
            if os.name == 'nt':
                stream.seek(0)
                msvcrt.locking(stream.fileno(), msvcrt.LK_UNLCK, 1)
            else:
                fcntl.flock(stream.fileno(), fcntl.LOCK_UN)
        stream.close()


def own_child_tree(child):
    """Attach the owned process to a private Windows job, without taskkill or process scanning."""
    if os.name == 'nt':
        import ctypes
        from ctypes import wintypes
        kernel = ctypes.WinDLL('kernel32', use_last_error=True)
        kernel.CreateJobObjectW.argtypes = [ctypes.c_void_p, wintypes.LPCWSTR]
        kernel.CreateJobObjectW.restype = wintypes.HANDLE
        kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
        kernel.OpenProcess.restype = wintypes.HANDLE
        kernel.AssignProcessToJobObject.argtypes = [wintypes.HANDLE, wintypes.HANDLE]
        kernel.AssignProcessToJobObject.restype = wintypes.BOOL
        kernel.TerminateJobObject.argtypes = [wintypes.HANDLE, wintypes.UINT]
        kernel.TerminateJobObject.restype = wintypes.BOOL
        kernel.SetInformationJobObject.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD]
        kernel.SetInformationJobObject.restype = wintypes.BOOL
        kernel.CloseHandle.argtypes = [wintypes.HANDLE]
        kernel.CloseHandle.restype = wintypes.BOOL
        handle = kernel.CreateJobObjectW(None, None)
        process = kernel.OpenProcess(0x0101, False, child.pid)
        try:
            if not handle or not process or not kernel.AssignProcessToJobObject(handle, process):
                error = ctypes.get_last_error()
                try:
                    child.wait(timeout=.5)
                except subprocess.TimeoutExpired:
                    pass
                if child.poll() is not None:
                    # A client that already exited cannot join the job (ACCESS_DENIED): there is
                    # no process tree left to own, and its output is still in the pipes.
                    if handle:
                        kernel.CloseHandle(handle)
                    return
                raise ctypes.WinError(error)
            class BasicLimits(ctypes.Structure):
                _fields_ = [('per_process', ctypes.c_longlong), ('per_job', ctypes.c_longlong),
                    ('flags', wintypes.DWORD), ('minimum_working_set', ctypes.c_size_t),
                    ('maximum_working_set', ctypes.c_size_t), ('active_processes', wintypes.DWORD),
                    ('affinity', ctypes.c_size_t), ('priority', wintypes.DWORD), ('scheduling', wintypes.DWORD)]
            class ExtendedLimits(ctypes.Structure):
                _fields_ = [('basic', BasicLimits), ('io', ctypes.c_ulonglong * 6),
                    ('process_memory', ctypes.c_size_t), ('job_memory', ctypes.c_size_t),
                    ('peak_process', ctypes.c_size_t), ('peak_job', ctypes.c_size_t)]
            limits = ExtendedLimits()
            limits.basic.flags = 0x2000  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            if not kernel.SetInformationJobObject(handle, 9, ctypes.byref(limits), ctypes.sizeof(limits)):
                raise ctypes.WinError(ctypes.get_last_error())
        except Exception:
            if handle:
                kernel.CloseHandle(handle)
            child.kill()
            child.wait(timeout=5)
            raise
        finally:
            if process:
                kernel.CloseHandle(process)
        child._native_job = (kernel, handle)


def stop_child(child):
    native_job = getattr(child, '_native_job', None)
    if native_job:
        kernel, handle = native_job
        kernel.TerminateJobObject(handle, 1)
        kernel.CloseHandle(handle)
        child._native_job = None
    elif child.poll() is None and os.name != 'nt':
        import signal
        os.killpg(child.pid, signal.SIGTERM)
    elif child.poll() is None:
        child.kill()
    try:
        child.wait(timeout=5)
    except subprocess.TimeoutExpired:
        child.kill()
        child.wait(timeout=5)


def event_summary(event):
    typ = event.get('type')
    if typ == 'item.completed':
        item = event.get('item', {})
        return str(item.get('text') or item.get('aggregated_output') or item.get('type', ''))
    if typ == 'assistant':
        content = event.get('message', {}).get('content', [])
        return '\n'.join(b.get('text', '') for b in content if isinstance(b, dict) and b.get('type') == 'text')
    if typ == 'result':
        return str(event.get('result') or event.get('errors') or event.get('subtype', ''))
    if typ in ('error', 'turn.failed'):
        error = event.get('error', event)
        return str(error.get('message', error)) if isinstance(error, dict) else str(error)
    return ''


def api_profile(store, provider):
    """Separate home for runs on the user's paid API key: never a subscription profile."""
    home = store.root / 'api' / provider
    private_dir(home)
    if provider == 'codex' and not (home / 'config.toml').exists():
        (home / 'config.toml').write_text('model_provider = "openai"\n', encoding='utf-8')
    return {'id': 'api-' + provider, 'provider': provider, 'label': 'Chave de API (cobrança por uso)',
        'home': str(home)}


def run_attempt(store, job, profile, command, sid, timeout, api_key=None):
    provider = job['provider']
    text = CONTINUE if sid else job['prompt']
    opts = {'creationflags': subprocess.CREATE_NO_WINDOW} if os.name == 'nt' else {'start_new_session': True}
    child = subprocess.Popen(command + run_args(provider, job['model'], text, sid, bool(job.get('edits'))),
        cwd=job['cwd'], env=native_env(profile, api_key=api_key), stdin=subprocess.PIPE,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
        encoding='utf-8', errors='replace', **opts)
    try:
        own_child_tree(child)
    except Exception:
        for stream in (child.stdin, child.stdout, child.stderr):
            stream.close()
        raise
    messages = queue.Queue(maxsize=128)
    done = threading.Event()

    def read(stream, channel):
        try:
            while not done.is_set():
                line = stream.readline(1_000_001)
                if not line:
                    break
                while not done.is_set():
                    try:
                        messages.put((channel, line), timeout=.2)
                        break
                    except queue.Full:
                        pass
        finally:
            stream.close()
            if not done.is_set():
                messages.put((channel, None))

    readers = [threading.Thread(target=read, args=(stream, channel), daemon=True)
        for stream, channel in [(child.stdout, 'stdout'), (child.stderr, 'stderr')]]
    for thread in readers:
        thread.start()
    def send_input():
        try:
            child.stdin.write(text)
            child.stdin.close()
        except (OSError, ValueError):
            # Process completion/cancellation closes the pipe. The terminal event/exit code
            # determines the outcome; an input writer must never block the supervisor.
            try:
                child.stdin.close()
            except (OSError, ValueError):
                pass
    writer = threading.Thread(target=send_input, daemon=True)
    writer.start()
    exhausted, completed, failed, end_reason = False, False, False, None
    resets_at = None
    opened = 2
    began = time.monotonic()
    try:
        while opened:
            if store.job(job['id'])['cancel']:
                end_reason = 'cancelled'
                break
            if time.monotonic() - began >= timeout:
                end_reason = 'timeout'
                break
            try:
                channel, line = messages.get(timeout=.15)
            except queue.Empty:
                continue
            if line is None:
                opened -= 1
                continue
            if len(line) > 1_000_000:
                raise ValueError('Evento excede o limite de 1 MB')
            if channel == 'stderr':
                store.log(job['id'], 'diagnostic', line.strip())
                continue
            try:
                event = json.loads(line)
            except json.JSONDecodeError:
                store.log(job['id'], 'diagnostic', line.strip())
                continue
            if not isinstance(event, dict):
                continue
            typ = event.get('type')
            candidate = (event.get('thread_id') if typ == 'thread.started' else
                event.get('session_id') if typ == 'system' and event.get('subtype') == 'init' else None)
            if candidate:
                if not valid_session(candidate) or (sid and sid != candidate):
                    raise ValueError('O cliente retornou uma sessão diferente da retomada solicitada')
                sid = candidate
                store.update_job(job['id'], session_id=sid)
            exhausted |= quota_exhausted(provider, event)
            resets_at = quota_reset_at(provider, event) or resets_at
            if typ == 'turn.completed' or (typ == 'result' and event.get('subtype') == 'success' and not event.get('is_error')):
                completed = True
                failed = False
            if typ in ('turn.failed', 'error') or (typ == 'result' and event.get('is_error')):
                failed = True
                completed = False
            summary = event_summary(event)
            if summary:
                store.log(job['id'], 'output', summary)
        if end_reason:
            stop_child(child)
            return end_reason, sid
        code = child.wait(timeout=max(1, min(10, timeout)))
        if completed and not failed and code == 0:
            return 'completed', sid
        if exhausted:
            if resets_at:
                store.update_job(job['id'], quota_resets_at=resets_at)
            return 'quota', sid
        return 'failed', sid
    finally:
        done.set()
        stop_child(child)
        for thread in readers:
            thread.join(timeout=1)
        writer.join(timeout=1)


def run_job(store, jid, executables=None, timeout=3600, api_key=None):
    try:
        with worker_lock(store.root):
            job = store.job(jid)
            if job['status'] != 'queued':
                return
            store.update_job(jid, status='running')
            began = time.monotonic()
            try:
                command = (executables or {}).get(job['provider']) or find_cli(job['provider'])
                if job.get('auth_mode') == 'api_key':
                    run_api_job(store, job, command, api_key, timeout - (time.monotonic() - began))
                    return
                profile = store.active_profile(job['provider'])
                if profile is None:
                    store.log(jid, 'status', 'Nenhuma conta ativa neste serviço. Ative uma conta e tente de novo.')
                    store.update_job(jid, status='no_accounts')
                    return
                if executables is None:
                    auth = auth_status(profile, timeout=30)
                    if not auth['authenticated']:
                        store.log(jid, 'auth', f'{profile["label"]}: assinatura não autenticada. Use “Entrar” e tente de novo.')
                        store.update_job(jid, status='failed')
                        return
                validate_native_routes(profile, job['cwd'])
                store.update_job(jid, profile_id=profile['id'])
                store.log(jid, 'status', f'Conta: {profile["label"]} | modelo: {job["model"]}')
                sid = None
                if job.get('resume_session'):
                    # The conversation lives in the home of the account that ran out. Continue it
                    # only on that same account; another account starts from the worktree state.
                    if job.get('resume_profile') == profile['id']:
                        sid = job['resume_session']
                        store.log(jid, 'status', 'Retomando a conversa pausada pela cota.')
                    else:
                        store.log(jid, 'status', 'Conta diferente da que pausou: recomeçando a conversa '
                            'a partir dos arquivos da pasta de trabalho.')
                status, _sid = run_attempt(store, job, profile, command, sid,
                    max(.01, timeout - (time.monotonic() - began)))
                store.update_job(jid, status=status)
                if status == 'quota':
                    store.log(jid, 'quota', 'O cliente informou que o limite de uso da assinatura acabou. '
                        'A tarefa parou e não foi transferida para outra conta. Aguarde a renovação.')
                elif status == 'failed':
                    store.log(jid, 'error', 'O cliente falhou. Confira login, modelo, conexão e permissões.')
            except Exception as exc:
                store.log(jid, 'error', str(exc))
                store.update_job(jid, status='failed')
    except OSError:
        store.update_job(jid, status='busy')
        store.log(jid, 'error', 'Já existe uma tarefa supervisionada em execução.')


def run_api_job(store, job, command, api_key, timeout):
    jid = job['id']
    if not isinstance(api_key, str) or not api_key.strip():
        store.log(jid, 'error', 'Chave de API da reserva não recebida.')
        store.update_job(jid, status='failed')
        return
    profile = api_profile(store, job['provider'])
    validate_native_routes(profile, job['cwd'], api_mode=True)
    store.update_job(jid, profile_id=profile['id'])
    store.log(jid, 'status', f'Reserva: chave de API (cobrança por uso) | modelo: {job["model"]}')
    status, _sid = run_attempt(store, job, profile, command, None, max(.01, timeout),
        api_key=api_key.strip())
    # A limit on the paid key is not a subscription quota: report it as a failure.
    store.update_job(jid, status='completed' if status == 'completed' else
        ('failed' if status == 'quota' else status))
    if status != 'completed':
        store.log(jid, 'error', 'A execução pela chave de API não terminou. Confira saldo, limites e modelo.')


def auth_status(profile, timeout=30):
    provider = profile['provider']
    args = ['login', 'status'] if provider == 'codex' else ['auth', 'status', '--json']
    opts = {'creationflags': subprocess.CREATE_NO_WINDOW} if os.name == 'nt' else {}
    result = subprocess.run(find_cli(provider) + args, env=native_env(profile),
        capture_output=True, encoding='utf-8', errors='replace', timeout=timeout, **opts)
    if provider == 'claude':
        try:
            data = json.loads(result.stdout)
        except json.JSONDecodeError:
            return {'authenticated': False, 'message': 'Login não confirmado pelo CLI'}
        # Strict whitelist. Never send the full auth object to the UI or log.
        return {'authenticated': bool(data.get('loggedIn')) and data.get('authMethod') == 'claude.ai',
            'message': data.get('email') or 'Login necessário', 'method': data.get('authMethod')}
    output = result.stdout + result.stderr
    native = result.returncode == 0 and 'chatgpt' in output.lower()
    return {'authenticated': native, 'message': 'ChatGPT autenticado' if native else 'Login ChatGPT necessário'}


def login(profile):
    args = ['login'] if profile['provider'] == 'codex' else ['auth', 'login', '--claudeai']
    opts = {'creationflags': subprocess.CREATE_NEW_CONSOLE} if os.name == 'nt' else {}
    return subprocess.Popen(find_cli(profile['provider']) + args, env=native_env(profile), **opts)


def start_worker(store, jid, api_key=None):
    opts = {'creationflags': subprocess.CREATE_NO_WINDOW} if os.name == 'nt' else {'start_new_session': True}
    # pythonw is valid for the GUI, but workers use python.exe for reliable stdio handles.
    executable = Path(sys.executable)
    if executable.name.lower() == 'pythonw.exe':
        executable = executable.with_name('python.exe')
    worker = subprocess.Popen([str(executable), str(Path(__file__).resolve()), '--data', str(store.root),
        'worker', jid], stdin=subprocess.PIPE if api_key else subprocess.DEVNULL,
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, **opts)
    if api_key:
        # The key goes through the pipe only: never argv, environment of the bridge or the database.
        worker.stdin.write(api_key.encode('utf-8'))
        worker.stdin.close()
    return worker


# ---------------------------------------------------------------------------
# Account overview (read-only): who is logged in on each profile and how much of the
# subscription's 5-hour and weekly windows is left. Tokens are read from the profile's own
# CLI home only to ask the provider for this account's usage; they never leave this process,
# are never logged and are never returned. Nothing here switches accounts automatically.
CLAUDE_USAGE_URL = 'https://api.anthropic.com/api/oauth/usage'
CODEX_USAGE_URL = 'https://chatgpt.com/backend-api/wham/usage'
USAGE_AGENT = 'AGENTES-MANEGER (leitura de cota)'


def _read_json(path):
    try:
        return json.loads(Path(path).read_text(encoding='utf-8'))
    except (OSError, ValueError):
        return None


def _iso(value):
    """Epoch seconds/ms or ISO text -> ISO 8601 UTC text, or None."""
    if value is None or value == '':
        return None
    if isinstance(value, (int, float)):
        seconds = value / 1000 if value > 1e12 else value
        return time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime(seconds))
    return str(value)[:40]


def _window(used, resets_at):
    try:
        used = float(used)
    except (TypeError, ValueError):
        return None
    used = max(0.0, min(100.0, used))
    return {'used_percent': round(used, 1), 'remaining_percent': round(100 - used),
        'resets_at': _iso(resets_at)}


def _http_json(url, headers, timeout):
    import urllib.request
    request = urllib.request.Request(url, headers={**headers, 'User-Agent': USAGE_AGENT,
        'Accept': 'application/json'})
    with urllib.request.urlopen(request, timeout=timeout) as response:
        return json.loads(response.read(1_000_000).decode('utf-8'))


def _jwt_claims(token):
    import base64
    try:
        part = token.split('.')[1]
        return json.loads(base64.urlsafe_b64decode(part + '=' * (-len(part) % 4)))
    except Exception:
        return {}


def claude_usage(profile, fetch=_http_json, timeout=8):
    home = Path(profile['home'])
    account = (_read_json(home / '.claude.json') or {}).get('oauthAccount') or {}
    oauth = (_read_json(home / '.credentials.json') or {}).get('claudeAiOauth') or {}
    result = {'email': account.get('emailAddress'), 'plan': oauth.get('subscriptionType'),
        'connected': bool(oauth.get('accessToken')), 'five_hour': None, 'weekly': None,
        'source': None, 'error': None}
    token = oauth.get('accessToken')
    if not token:
        result['error'] = 'Login necessário'
        return result
    expires = oauth.get('expiresAt')
    if isinstance(expires, (int, float)) and expires / (1000 if expires > 1e12 else 1) < time.time():
        result['error'] = 'Sessão expirada. Use a conta numa tarefa ou clique em Entrar para renovar.'
        return result
    try:
        data = fetch(CLAUDE_USAGE_URL, {'Authorization': f'Bearer {token}',
            'anthropic-beta': 'oauth-2025-04-20'}, timeout)
    except Exception as error:
        result['error'] = f'Cota indisponível agora ({type(error).__name__})'
        return result
    for key, name in (('five_hour', 'five_hour'), ('seven_day', 'weekly')):
        block = data.get(key) if isinstance(data, dict) else None
        if isinstance(block, dict):
            result[name] = _window(block.get('utilization'), block.get('resets_at'))
    result['source'] = 'api'
    return result


def _codex_windows(limits):
    """Accepts the backend shape (primary_window) and the CLI session shape (primary)."""
    out = {'five_hour': None, 'weekly': None}
    if not isinstance(limits, dict):
        return out
    for key in ('primary_window', 'secondary_window', 'primary', 'secondary'):
        block = limits.get(key)
        if not isinstance(block, dict):
            continue
        minutes = block.get('window_minutes') or block.get('window_duration_mins')
        if minutes is None and block.get('limit_window_seconds') is not None:
            minutes = (int(block['limit_window_seconds']) + 59) // 60
        resets = block.get('resets_at') or block.get('reset_at')
        if resets is None and block.get('reset_after_seconds', block.get('resets_in_seconds')) is not None:
            resets = time.time() + float(block.get('reset_after_seconds', block.get('resets_in_seconds')))
        window = _window(block.get('used_percent'), resets)
        slot = 'weekly' if (minutes or 0) >= 1440 else 'five_hour' if minutes else (
            'five_hour' if key.startswith('primary') else 'weekly')
        if window and out[slot] is None:
            out[slot] = window
    return out


def _codex_session_limits(home, max_files=20):
    """Latest rate-limit snapshot the Codex CLI wrote to its own session logs (offline)."""
    files = sorted((home / 'sessions').rglob('rollout-*.jsonl'), key=lambda p: p.stat().st_mtime,
        reverse=True)[:max_files] if (home / 'sessions').is_dir() else []
    for path in files:
        try:
            lines = path.read_text(encoding='utf-8', errors='replace').splitlines()
        except OSError:
            continue
        for line in reversed(lines):
            if '"rate_limits"' not in line:
                continue
            try:
                event = json.loads(line)
            except ValueError:
                continue
            payload = event.get('payload', event) if isinstance(event, dict) else {}
            limits = payload.get('rate_limits') if isinstance(payload, dict) else None
            if isinstance(limits, dict):
                return limits, path.stat().st_mtime
    return None, None


def codex_usage(profile, fetch=_http_json, timeout=8):
    home = Path(profile['home'])
    tokens = (_read_json(home / 'auth.json') or {}).get('tokens') or {}
    claims = _jwt_claims(tokens.get('id_token') or '')
    auth = claims.get('https://api.openai.com/auth') or {}
    result = {'email': claims.get('email'), 'plan': auth.get('chatgpt_plan_type'),
        'connected': bool(tokens.get('access_token')), 'five_hour': None, 'weekly': None,
        'source': None, 'error': None}
    if tokens.get('access_token'):
        headers = {'Authorization': f"Bearer {tokens['access_token']}"}
        if tokens.get('account_id'):
            headers['ChatGPT-Account-Id'] = str(tokens['account_id'])
        try:
            data = fetch(CODEX_USAGE_URL, headers, timeout)
            if isinstance(data, dict):
                result.update(_codex_windows(data.get('rate_limit')))
                result['plan'] = data.get('plan_type') or result['plan']
                if result['five_hour'] or result['weekly']:
                    result['source'] = 'api'
                    return result
        except Exception as error:
            result['error'] = f'Cota indisponível agora ({type(error).__name__})'
    limits, seen = _codex_session_limits(home)
    if limits:
        result.update(_codex_windows(limits))
        result.update(source='sessao', updated_at=_iso(seen), error=None)
    elif not tokens.get('access_token'):
        result['error'] = 'Login necessário'
    return result


def account_usage(profile, fetch=_http_json):
    reader = claude_usage if profile['provider'] == 'claude' else codex_usage
    try:
        return reader(profile, fetch=fetch)
    except Exception as error:  # never break the overview because of one profile
        return {'connected': False, 'five_hour': None, 'weekly': None, 'source': None,
            'error': f'Falha ao ler a conta ({type(error).__name__})'}


def overview(store, fetch=_http_json):
    """Profiles with login, plan, quota windows and last use, for the Contas page and Painel."""
    from concurrent.futures import ThreadPoolExecutor
    profiles = store.profiles()
    with store.db() as db:
        rows = db.execute('SELECT profile_id, MAX(created) AS last, COUNT(*) AS total, '
            "SUM(status='running') AS running FROM jobs WHERE profile_id IS NOT NULL GROUP BY profile_id").fetchall()
        last_status = {r['profile_id']: r['status'] for r in db.execute(
            'SELECT profile_id, status FROM jobs j WHERE created = (SELECT MAX(created) FROM jobs '
            'WHERE profile_id = j.profile_id) AND profile_id IS NOT NULL')}
    stats = {r['profile_id']: dict(r) for r in rows}
    with ThreadPoolExecutor(max_workers=max(1, min(8, len(profiles)))) as pool:
        usages = list(pool.map(lambda p: account_usage(p, fetch), profiles))
    accounts = []
    for profile, usage in zip(profiles, usages):
        stat = stats.get(profile['id'], {})
        accounts.append({'id': profile['id'], 'provider': profile['provider'], 'label': profile['label'],
            'active': bool(profile['enabled']), 'email': usage.get('email'), 'plan': usage.get('plan'),
            'connected': bool(usage.get('connected')), 'five_hour': usage.get('five_hour'),
            'weekly': usage.get('weekly'), 'source': usage.get('source'),
            'updated_at': usage.get('updated_at') or _iso(time.time()), 'error': usage.get('error'),
            'last_used': stat.get('last'), 'jobs': stat.get('total') or 0,
            'running': bool(stat.get('running')), 'last_status': last_status.get(profile['id'])})
    return {'accounts': accounts}


def bridge(store, request):
    """Allowlisted JSON boundary used by Tauri and the authenticated headless admin API."""
    action = request.get('action')
    if action == 'snapshot':
        jobs = [{k: v for k, v in j.items() if k not in ('prompt', 'output')}
            for j in store.jobs()]
        return {'profiles': store.profiles(), 'jobs': jobs}
    if action == 'overview':
        return overview(store)
    if action == 'add':
        return store.add_profile(request.get('provider'), request.get('label'))
    if action == 'auth':
        return auth_status(store.profile(request.get('id')))
    if action == 'login':
        if os.name != 'nt':
            raise ValueError('Neste sistema, conclua o login pela CLI: python manager.py login ID_DO_PERFIL')
        process = login(store.profile(request.get('id')))
        return {'started': True, 'pid': process.pid}
    if action == 'update':
        enabled = request.get('enabled')
        if not isinstance(enabled, bool):
            raise ValueError('Estado de perfil inválido')
        store.update_profile(request.get('id'), enabled=enabled)
        return {'saved': True}
    if action == 'run':
        auth_mode = request.get('auth') or 'subscription'
        api_key = request.get('apiKey') if auth_mode == 'api_key' else None
        if auth_mode == 'api_key' and (not isinstance(api_key, str) or not 8 <= len(api_key.strip()) <= 400):
            raise ValueError('Chave de API da reserva ausente ou inválida')
        job = store.create_job(request.get('provider'), request.get('model'),
            request.get('cwd'), request.get('prompt'), edits=request.get('edits') is True,
            resume_session=request.get('resumeSession') or None,
            resume_profile=request.get('resumeProfile') or None, auth_mode=auth_mode)
        try:
            start_worker(store, job['id'], api_key)
        except Exception:
            store.update_job(job['id'], status='failed')
            raise
        return {'id': job['id']}
    if action == 'job':
        job = store.job(request.get('id'))
        if job.get('profile_id'):
            try:
                job['profile_label'] = store.profile(job['profile_id'])['label']
            except ValueError:
                job['profile_label'] = 'Chave de API' if str(job['profile_id']).startswith('api-') else ''
        return job
    if action == 'cancel':
        store.cancel(request.get('id'))
        return {'cancelled': True}
    raise ValueError('Ação não suportada')


def main():
    parser = argparse.ArgumentParser(description='AGENTES MANEGER — contas próprias, modelos nativos')
    parser.add_argument('--data', type=Path)
    sub = parser.add_subparsers(dest='action')
    sub.add_parser('bridge')
    sub.add_parser('profiles')
    p = sub.add_parser('add'); p.add_argument('provider', choices=PROVIDERS); p.add_argument('label')
    for action in ('login', 'auth-status', 'enable', 'disable', 'cancel', 'status', 'worker'):
        p = sub.add_parser(action); p.add_argument('id')
    p = sub.add_parser('run')
    p.add_argument('provider', choices=PROVIDERS); p.add_argument('--model', required=True)
    p.add_argument('--cwd', required=True); p.add_argument('--prompt', required=True)
    args = parser.parse_args()
    store = Store(args.data)
    store.reconcile()
    action = args.action or 'profiles'
    if action == 'bridge':
        try:
            content = sys.stdin.buffer.read(150_001)
            if len(content) > 150_000:
                raise ValueError('Solicitação excede 150 KB')
            payload = json.loads(content.decode('utf-8'))
            if not isinstance(payload, dict):
                raise ValueError('Solicitação inválida')
            value = bridge(store, payload)
            print(json.dumps({'ok': True, 'value': value}, ensure_ascii=True))
        except Exception as exc:
            print(json.dumps({'ok': False, 'error': safe_text(str(exc))}, ensure_ascii=True))
    elif action == 'profiles':
        print(json.dumps(store.profiles(), ensure_ascii=False, indent=2))
    elif action == 'add':
        print(json.dumps(store.add_profile(args.provider, args.label), ensure_ascii=False))
    elif action == 'login':
        raise SystemExit(login(store.profile(args.id)).wait())
    elif action == 'auth-status':
        print(json.dumps(auth_status(store.profile(args.id)), ensure_ascii=False))
    elif action in ('enable', 'disable'):
        store.update_profile(args.id, enabled=action == 'enable')
    elif action == 'cancel':
        store.cancel(args.id)
    elif action == 'status':
        print(json.dumps(store.job(args.id), ensure_ascii=False, indent=2))
    elif action == 'worker':
        api_key = None
        if store.job(args.id).get('auth_mode') == 'api_key':
            api_key = sys.stdin.read(401).strip()
        run_job(store, args.id, api_key=api_key)
    elif action == 'run':
        job = store.create_job(args.provider, args.model, args.cwd, args.prompt)
        run_job(store, job['id'])
        print(json.dumps(store.job(job['id']), ensure_ascii=False, indent=2))


if __name__ == '__main__':
    main()
