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
CONTINUE = ('Continue the interrupted task from the persisted conversation. First inspect the '
            'current workspace and completed tool results. Do not repeat completed actions or '
            'restart the original task. If an action outcome is uncertain, verify it before proceeding.')
MAX_OUTPUT = 512_000
MAX_TRANSCRIPT = 64 * 1024 * 1024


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
            db.execute('INSERT INTO profiles(id,provider,label,home) VALUES(?,?,?,?)',
                (pid, provider, label, str(home)))
        return self.profile(pid)

    def update_profile(self, pid, *, enabled=None, depleted=None):
        self.profile(pid)
        with self.db() as db:
            for key, val in [('enabled', enabled), ('depleted', depleted)]:
                if val is not None:
                    db.execute(f'UPDATE profiles SET {key}=? WHERE id=?', (bool(val), pid))

    def create_job(self, provider, model, cwd, prompt):
        if not isinstance(cwd, str) or not cwd.strip() or not Path(cwd).is_absolute():
            raise ValueError('Selecione uma pasta de trabalho existente pelo caminho absoluto')
        path = Path(cwd).resolve()
        if provider not in PROVIDERS or not path.is_dir():
            raise ValueError('Selecione um serviço e uma pasta existente')
        if not isinstance(model, str) or not re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9._:/-]{0,119}', model):
            raise ValueError('Informe o identificador exato do modelo nativo')
        if not isinstance(prompt, str) or not prompt.strip() or len(prompt) > 100_000:
            raise ValueError('Informe uma tarefa de até 100.000 caracteres')
        jid = uuid.uuid4().hex
        with self.db() as db:
            db.execute('INSERT INTO jobs(id,provider,model,cwd,prompt,status,created) '
                'VALUES(?,?,?,?,?,?,?)', (jid, provider, model, str(path), prompt, 'queued', time.time()))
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
        allowed = {'status', 'profile_id', 'session_id', 'cancel'}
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


def native_env(profile, parent=None):
    env = dict(os.environ if parent is None else parent)
    for name in list(env):
        upper = name.upper()
        if (upper.startswith(('OPENAI_', 'ANTHROPIC_', 'CLAUDE_', 'CODEX_', 'CHATGPT_'))
                or upper == 'CLAUDECODE'):
            env.pop(name)
    # Set only the corresponding native home; no API gateway or credential injection.
    env['CODEX_HOME' if profile['provider'] == 'codex' else 'CLAUDE_CONFIG_DIR'] = profile['home']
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
    if found:
        candidates.insert(0, Path(found))
    for candidate in candidates:
        if candidate.is_file():
            return [str(candidate.resolve())]
    raise FileNotFoundError(f'CLI oficial {provider} não encontrado. Instale-o antes de continuar.')


def run_args(provider, model, prompt, session_id):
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
    if session_id:
        args += ['--resume', session_id]
    return args


def validate_native_routes(profile, cwd):
    """Fail closed if settings would silently replace the subscription provider."""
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
            alternate = bool(data.get('apiKeyHelper') or data.get('forceLoginMethod') == 'console')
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


def valid_session(sid):
    try:
        return str(uuid.UUID(str(sid))) == sid
    except (ValueError, TypeError, AttributeError):
        return False


def copy_transcript(source, target, sid):
    if not valid_session(sid) or source['provider'] != target['provider']:
        raise ValueError('Sessão inválida ou serviços diferentes; retomada interrompida')
    folder = 'sessions' if source['provider'] == 'codex' else 'projects'
    home = Path(source['home']).resolve()
    base = home / folder
    matches = []
    for path in base.rglob(f'*{sid}*.jsonl'):
        if path.is_symlink() or not path.resolve().is_relative_to(home):
            raise ValueError('Transcript fora do perfil')
        if path.name == f'{sid}.jsonl' or path.name.endswith(f'-{sid}.jsonl'):
            matches.append(path)
    if len(matches) != 1:
        raise ValueError('Transcript da sessão ausente ou ambíguo; não vou repetir a tarefa')
    path = matches[0]
    if path.stat().st_size > MAX_TRANSCRIPT:
        raise ValueError('Transcript excede 64 MB; é necessária retomada manual')
    if source['provider'] == 'codex':
        with path.open(encoding='utf-8') as stream:
            first = json.loads(stream.readline(MAX_TRANSCRIPT))
        if first.get('type') != 'session_meta' or first.get('payload', {}).get('id') != sid:
            raise ValueError('Identidade do transcript não corresponde à sessão')
    else:
        found = False
        with path.open(encoding='utf-8') as stream:
            for line in stream:
                if json.loads(line).get('sessionId') == sid:
                    found = True
                    break
        if not found:
            raise ValueError('Transcript Claude sem identidade verificável')
    destination = Path(target['home']) / path.relative_to(home)
    if destination.exists():
        raise ValueError('Já existe um transcript no destino; conflito exige retomada manual')
    private_dir(destination.parent)
    with path.open('rb') as src, destination.open('xb') as dst:
        shutil.copyfileobj(src, dst)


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
                raise ctypes.WinError(ctypes.get_last_error())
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


def run_attempt(store, job, profile, command, sid, timeout):
    provider = job['provider']
    text = CONTINUE if sid else job['prompt']
    opts = {'creationflags': subprocess.CREATE_NO_WINDOW} if os.name == 'nt' else {'start_new_session': True}
    child = subprocess.Popen(command + run_args(provider, job['model'], text, sid),
        cwd=job['cwd'], env=native_env(profile), stdin=subprocess.PIPE,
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
            return 'quota', sid
        return 'failed', sid
    finally:
        done.set()
        stop_child(child)
        for thread in readers:
            thread.join(timeout=1)
        writer.join(timeout=1)


def run_job(store, jid, executables=None, timeout=3600):
    try:
        with worker_lock(store.root):
            job = store.job(jid)
            if job['status'] != 'queued':
                return
            store.update_job(jid, status='running')
            tried, sid, previous = set(), None, None
            began = time.monotonic()
            try:
                command = (executables or {}).get(job['provider']) or find_cli(job['provider'])
                while True:
                    if store.job(jid)['cancel']:
                        store.update_job(jid, status='cancelled')
                        return
                    if time.monotonic() - began >= timeout:
                        store.update_job(jid, status='timeout')
                        return
                    candidates = [p for p in store.profiles(job['provider']) if p['enabled']
                        and not p['depleted'] and p['id'] not in tried]
                    if not candidates:
                        store.log(jid, 'status', 'Nenhuma conta disponível neste serviço. Não houve troca de modelo.')
                        store.update_job(jid, status='no_accounts')
                        return
                    profile = candidates[0]
                    tried.add(profile['id'])
                    if executables is None:
                        auth = auth_status(profile, timeout=max(.1, min(30, timeout - (time.monotonic() - began))))
                        if not auth['authenticated']:
                            store.log(jid, 'auth', f'{profile["label"]}: assinatura não autenticada; perfil ignorado.')
                            continue
                    if previous:
                        if not sid:
                            store.update_job(jid, status='resume_required')
                            store.log(jid, 'error', 'Cliente não informou o ID da sessão; retomada manual necessária.')
                            return
                        try:
                            copy_transcript(previous, profile, sid)
                        except (OSError, ValueError) as exc:
                            store.update_job(jid, status='resume_required')
                            store.log(jid, 'error', str(exc))
                            return
                        store.log(jid, 'switch', f'{previous["label"]} → {profile["label"]}; '
                            f'mesmo modelo {job["model"]}; retomada {sid}')
                    validate_native_routes(profile, job['cwd'])
                    store.update_job(jid, profile_id=profile['id'])
                    store.log(jid, 'status', f'Conta: {profile["label"]} | modelo: {job["model"]}')
                    status, sid = run_attempt(store, job, profile, command, sid,
                        max(.01, timeout - (time.monotonic() - began)))
                    if status != 'quota':
                        store.update_job(jid, status=status)
                        if status == 'failed':
                            store.log(jid, 'error', 'O cliente falhou sem um sinal de cota reconhecido. '
                                'Confira login, modelo, conexão e permissões; a conta não foi trocada.')
                        return
                    store.update_profile(profile['id'], depleted=True)
                    store.log(jid, 'quota', 'Esgotamento confirmado pelo cliente. Perfil suspenso até liberação manual.')
                    previous = profile
            except Exception as exc:
                store.log(jid, 'error', str(exc))
                store.update_job(jid, status='failed')
    except OSError:
        store.update_job(jid, status='busy')
        store.log(jid, 'error', 'Já existe uma tarefa supervisionada em execução.')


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


def start_worker(store, jid):
    opts = {'creationflags': subprocess.CREATE_NO_WINDOW} if os.name == 'nt' else {'start_new_session': True}
    # pythonw is valid for the GUI, but workers use python.exe for reliable stdio handles.
    executable = Path(sys.executable)
    if executable.name.lower() == 'pythonw.exe':
        executable = executable.with_name('python.exe')
    return subprocess.Popen([str(executable), str(Path(__file__).resolve()), '--data', str(store.root),
        'worker', jid], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, **opts)


NVIDIA_HOST = 'integrate.api.nvidia.com'


def nvidia_dpapi(value, protect):
    """DPAPI binds the encrypted key to the current Windows user."""
    if os.name != 'nt':
        raise ValueError('O cadastro de chaves NVIDIA requer Windows.')
    import ctypes as ct
    from ctypes import wintypes

    class Blob(ct.Structure):
        _fields_ = [('size', wintypes.DWORD), ('data', ct.c_void_p)]

    buffer = ct.create_string_buffer(value)
    incoming = Blob(len(value), ct.cast(buffer, ct.c_void_p))
    outgoing = Blob()
    function = ct.windll.crypt32.CryptProtectData if protect else ct.windll.crypt32.CryptUnprotectData
    function.argtypes = [ct.POINTER(Blob), ct.c_void_p, ct.c_void_p, ct.c_void_p, ct.c_void_p,
                         wintypes.DWORD, ct.POINTER(Blob)]
    free = ct.windll.kernel32.LocalFree
    free.argtypes = [ct.c_void_p]
    free.restype = ct.c_void_p
    try:
        if not function(ct.byref(incoming), None, None, None, None, 1, ct.byref(outgoing)):
            raise ValueError('O Windows não conseguiu acessar a chave protegida.')
        return ct.string_at(outgoing.data, outgoing.size)
    finally:
        ct.memset(buffer, 0, len(value))
        if outgoing.data:
            ct.memset(outgoing.data, 0, outgoing.size)
            free(outgoing.data)


def nvidia_sse(response, emit, show_reasoning):
    pending = []
    size = 0
    while raw := response.readline(MAX_OUTPUT + 1):
        size += len(raw)
        if size > 4 * MAX_OUTPUT:
            raise ValueError('A resposta NVIDIA excedeu o tamanho permitido.')
        line = raw.decode('utf-8').rstrip('\r\n')
        if line.startswith('data:'):
            field = line[5:]
            pending.append(field.removeprefix(' '))
        elif not line and pending:
            data = '\n'.join(pending)
            pending.clear()
            if data == '[DONE]':
                return
            chunk = json.loads(data)
            if not isinstance(chunk, dict) or chunk.get('error'):
                raise ValueError('A NVIDIA interrompeu a resposta em andamento.')
            for item in chunk.get('choices') or []:
                if item.get('index', 0) != 0:
                    continue
                delta = item.get('delta') or {}
                reasoning = delta.get('reasoning_content')
                content = delta.get('content')
                if show_reasoning and isinstance(reasoning, str) and reasoning:
                    emit({'kind': 'reasoning', 'text': reasoning})
                if isinstance(content, str) and content:
                    emit({'kind': 'answer', 'text': content})
    raise ValueError('A transmissão NVIDIA terminou antes da confirmação de conclusão.')


def nvidia_http(secret, payload=None, timeout=12, consume_stream=None):
    from http.client import HTTPSConnection, HTTPException

    connection = HTTPSConnection(NVIDIA_HOST, timeout=timeout)
    headers = {
        'Authorization': 'Bearer ' + secret,
        'Accept': 'text/event-stream' if consume_stream is not None else 'application/json',
    }
    try:
        if payload is None:
            connection.request('GET', '/v1/models', headers=headers)
        else:
            headers['Content-Type'] = 'application/json'
            connection.request('POST', '/v1/chat/completions', json.dumps(payload), headers)
        response = connection.getresponse()
        retry = response.getheader('Retry-After')
        if not 200 <= response.status < 300:
            return response.status, retry, None
        if consume_stream is not None:
            if response.headers.get_content_type() != 'text/event-stream':
                raise ValueError('A NVIDIA não retornou uma transmissão SSE.')
            consume_stream(response)
            return response.status, retry, None
        raw = response.read(2_000_001)
        if len(raw) > 2_000_000:
            raise ValueError('Resposta NVIDIA excedeu o limite de tamanho.')
        decoded = json.loads(raw)
        if not isinstance(decoded, dict):
            raise ValueError('Resposta NVIDIA inválida.')
        return response.status, retry, decoded
    except (OSError, HTTPException, UnicodeError, json.JSONDecodeError):
        raise ValueError('Falha de comunicação com a NVIDIA. Tente novamente.') from None
    finally:
        connection.close()


def nvidia_retry_delay(value):
    from email.utils import parsedate_to_datetime

    if value:
        try:
            seconds = int(value) if value.isascii() and value.isdecimal() and len(value) <= 12 else parsedate_to_datetime(value).timestamp() - time.time()
            return max(1, seconds)
        except (ValueError, TypeError, OverflowError, OSError):
            pass
    return 60


def nvidia_text(request, name, max_length):
    value = request.get(name)
    if not isinstance(value, str) or not value.strip() or len(value) > max_length:
        raise ValueError('Confira os campos obrigatórios da NVIDIA.')
    return value.strip()


def nvidia_status(code):
    if 200 <= code < 300:
        return 'available'
    if code == 429:
        return 'limited'
    if code in (401, 403):
        return 'denied'
    return 'error'


def nvidia_mark(store, key_id, code, retry):
    status = nvidia_status(code)
    until = time.time() + nvidia_retry_delay(retry) if status == 'limited' else 0
    with store.db() as db:
        db.execute('UPDATE nvidia_keys SET status=?, retry_at=? WHERE id=?', (status, until, key_id))
    return status


def nvidia_bridge(store, request, emit=None):
    action = request['action']
    with store.db() as db:
        db.execute('''CREATE TABLE IF NOT EXISTS nvidia_keys (
            id TEXT PRIMARY KEY, label TEXT NOT NULL, secret BLOB NOT NULL,
            status TEXT NOT NULL DEFAULT 'untested', retry_at REAL NOT NULL DEFAULT 0)''')
        if action == 'nvidia_list':
            return [dict(row) for row in db.execute('SELECT id,label,status,retry_at FROM nvidia_keys ORDER BY rowid')]
        if action == 'nvidia_add':
            label = nvidia_text(request, 'label', 80)
            key = nvidia_text(request, 'key', 512)
            if not re.fullmatch(r'nvapi-[A-Za-z0-9_-]+', key):
                raise ValueError('Informe uma chave de API NVIDIA válida (nvapi-…).')
            secret = nvidia_dpapi(key.encode('ascii'), True)
            db.execute('INSERT INTO nvidia_keys(id,label,secret) VALUES (?,?,?)', (uuid.uuid4().hex, label, secret))
            return {'saved': True}
        if action in ('nvidia_test', 'nvidia_remove'):
            key_id = nvidia_text(request, 'id', 64)
            if action == 'nvidia_remove':
                db.execute('DELETE FROM nvidia_keys WHERE id=?', (key_id,))
                return {'removed': True}
            key = db.execute('SELECT * FROM nvidia_keys WHERE id=?', (key_id,)).fetchone()
            if key is None:
                raise ValueError('Chave NVIDIA não encontrada.')
        elif action == 'nvidia_run':
            model = nvidia_text(request, 'model', 160)
            if not re.fullmatch(r'[A-Za-z0-9_./:-]+', model):
                raise ValueError('Informe o identificador do modelo NVIDIA.')
            prompt = nvidia_text(request, 'prompt', 20_000)
            keys = db.execute(
                "SELECT * FROM nvidia_keys WHERE retry_at <= ? AND status != 'denied' ORDER BY rowid",
                (time.time(),)).fetchall()
        else:
            raise ValueError('Ação NVIDIA não suportada.')

    if action == 'nvidia_test':
        secret = nvidia_dpapi(key['secret'], False).decode('ascii')
        code, retry, result = nvidia_http(secret)
        status = nvidia_mark(store, key['id'], code, retry)
        catalog = (result or {}).get('data', [])
        if not isinstance(catalog, list):
            raise ValueError('Catálogo de modelos NVIDIA inválido.')
        models = [item['id'] for item in catalog
                  if isinstance(item, dict) and isinstance(item.get('id'), str)]
        return {'status': status, 'models': models}

    deadline = time.monotonic() + (240 if emit is not None else 45)
    show_reasoning = request.get('show_reasoning', False)
    if not isinstance(show_reasoning, bool):
        raise ValueError('Opção de raciocínio inválida.')
    payload = {'model': model, 'messages': [{'role': 'user', 'content': prompt}], 'stream': emit is not None}
    # Nemotron exposes a template switch. Other models can still emit reasoning
    # through SSE using their provider defaults, which the UI can show or hide.
    if emit is not None and model.startswith('nvidia/nemotron-3-'):
        payload['chat_template_kwargs'] = {'enable_thinking': show_reasoning}
    switches = 0
    for candidate in keys:
        remaining = deadline - time.monotonic()
        if remaining < 1:
            raise ValueError('Tempo máximo de tentativa atingido.')
        secret = nvidia_dpapi(candidate['secret'], False).decode('ascii')
        if emit is None:
            code, retry, result = nvidia_http(secret, payload, timeout=min(remaining, 12))
        else:
            code, retry, result = nvidia_http(
                secret, payload, timeout=min(remaining, 60),
                consume_stream=lambda response: nvidia_sse(response, emit, show_reasoning))
        status = nvidia_mark(store, candidate['id'], code, retry)
        if status == 'limited':
            switches += 1
            continue
        if status == 'denied':
            raise ValueError('A NVIDIA recusou a chave ou o acesso ao modelo. Teste a conexão.')
        if status != 'available':
            raise ValueError(f'A NVIDIA recusou a solicitação (HTTP {code}).')
        if emit is not None:
            return {'model': model, 'label': candidate['label'], 'switches': switches}
        choices = result.get('choices')
        if not isinstance(choices, list) or not choices or not isinstance(choices[0], dict):
            raise ValueError('A NVIDIA não retornou uma resposta do modelo.')
        message = choices[0].get('message')
        answer = message.get('content') if isinstance(message, dict) else None
        if not isinstance(answer, str):
            raise ValueError('A NVIDIA não retornou conteúdo textual.')
        return {'model': model, 'label': candidate['label'], 'switches': switches, 'output': answer}
    raise ValueError('Nenhuma chave NVIDIA disponível agora. Confira os limites e as conexões.')


def bridge(store, request):
    """Allowlisted JSON boundary used by Tauri and the authenticated headless admin API."""
    action = request.get('action')
    if isinstance(action, str) and action.startswith('nvidia_'):
        return nvidia_bridge(store, request)
    if action == 'snapshot':
        jobs = [{k: v for k, v in j.items() if k not in ('prompt', 'output')}
            for j in store.jobs()]
        return {'profiles': store.profiles(), 'jobs': jobs}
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
        enabled, depleted = request.get('enabled'), request.get('depleted')
        if any(value is not None and not isinstance(value, bool) for value in (enabled, depleted)):
            raise ValueError('Estado de perfil inválido')
        store.update_profile(request.get('id'), enabled=enabled, depleted=depleted)
        return {'saved': True}
    if action == 'run':
        job = store.create_job(request.get('provider'), request.get('model'),
            request.get('cwd'), request.get('prompt'))
        try:
            start_worker(store, job['id'])
        except Exception:
            store.update_job(job['id'], status='failed')
            raise
        return {'id': job['id']}
    if action == 'job':
        return store.job(request.get('id'))
    if action == 'cancel':
        store.cancel(request.get('id'))
        return {'cancelled': True}
    raise ValueError('Ação não suportada')


def main():
    parser = argparse.ArgumentParser(description='AGENTES MANEGER — contas próprias, modelos nativos')
    parser.add_argument('--data', type=Path)
    sub = parser.add_subparsers(dest='action')
    sub.add_parser('bridge')
    sub.add_parser('bridge-stream')
    sub.add_parser('profiles')
    p = sub.add_parser('add'); p.add_argument('provider', choices=PROVIDERS); p.add_argument('label')
    for action in ('login', 'auth-status', 'enable', 'disable', 'retry', 'cancel', 'status', 'worker'):
        p = sub.add_parser(action); p.add_argument('id')
    p = sub.add_parser('run')
    p.add_argument('provider', choices=PROVIDERS); p.add_argument('--model', required=True)
    p.add_argument('--cwd', required=True); p.add_argument('--prompt', required=True)
    args = parser.parse_args()
    store = Store(args.data)
    store.reconcile()
    action = args.action or 'profiles'
    if action in ('bridge', 'bridge-stream'):
        def emit(event):
            print(json.dumps(event, ensure_ascii=True), flush=True)

        try:
            content = sys.stdin.buffer.read(150_001)
            if len(content) > 150_000:
                raise ValueError('Solicitação excede 150 KB')
            payload = json.loads(content.decode('utf-8'))
            if not isinstance(payload, dict):
                raise ValueError('Solicitação inválida')
            if action == 'bridge-stream':
                if payload.get('action') != 'nvidia_run':
                    raise ValueError('Ação de streaming não suportada.')
                value = nvidia_bridge(store, payload, emit=emit)
            else:
                value = bridge(store, payload)
            emit({'ok': True, 'value': value})
        except Exception as exc:
            emit({'ok': False, 'error': safe_text(str(exc))})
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
    elif action == 'retry':
        store.update_profile(args.id, depleted=False)
    elif action == 'cancel':
        store.cancel(args.id)
    elif action == 'status':
        print(json.dumps(store.job(args.id), ensure_ascii=False, indent=2))
    elif action == 'worker':
        run_job(store, args.id)
    elif action == 'run':
        job = store.create_job(args.provider, args.model, args.cwd, args.prompt)
        run_job(store, job['id'])
        print(json.dumps(store.job(job['id']), ensure_ascii=False, indent=2))


if __name__ == '__main__':
    main()
