import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from unittest.mock import patch

import manager as m


class NativeAccountsTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.store = m.Store(self.root / 'data')
        self.cwd = self.root / 'project'
        self.cwd.mkdir()

    def tearDown(self):
        self.tmp.cleanup()

    def profile(self, provider='codex', name='A'):
        return self.store.add_profile(provider, name)

    def test_profile_persists_without_tokens_or_existing_credentials(self):
        p = self.profile()
        self.assertEqual(m.Store(self.store.root).profiles()[0]['id'], p['id'])
        self.assertFalse((Path(p['home']) / 'auth.json').exists())
        self.assertIn('model_provider = "openai"', (Path(p['home']) / 'config.toml').read_text())
        with self.assertRaises(ValueError):
            self.store.add_profile('other', 'A')

    def test_refuses_unowned_nonempty_data_directory(self):
        unrelated = self.root / 'shared'
        unrelated.mkdir()
        (unrelated / 'keep.txt').write_text('private data outside manager')
        with self.assertRaisesRegex(ValueError, 'diretório de dados'):
            m.Store(unrelated)
        self.assertEqual((unrelated / 'keep.txt').read_text(), 'private data outside manager')

    def test_bridge_creates_profile_and_lists_only_public_metadata(self):
        request = {'action': 'add', 'provider': 'codex', 'label': 'Bridge account'}
        proc = subprocess.run([sys.executable, m.__file__, '--data', str(self.store.root), 'bridge'],
            input=json.dumps(request), capture_output=True, text=True, timeout=15)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        data = json.loads(proc.stdout)
        self.assertTrue(data['ok'])
        self.assertEqual(self.store.profiles()[0]['label'], 'Bridge account')

    def test_bridge_rejects_unknown_action(self):
        proc = subprocess.run([sys.executable, m.__file__, '--data', str(self.store.root), 'bridge'],
            input=json.dumps({'action': 'read-token'}), capture_output=True, text=True, timeout=15)
        data = json.loads(proc.stdout)
        self.assertFalse(data['ok'])
        self.assertNotIn('token', data.get('value', {}))

    def test_bridge_decodes_utf8_even_with_non_utf8_python_stdio(self):
        env = dict(os.environ, PYTHONIOENCODING='cp1252')
        payload = json.dumps({'action': 'add', 'provider': 'codex', 'label': 'Conta João 日本'}, ensure_ascii=False).encode('utf-8')
        proc = subprocess.run([sys.executable, m.__file__, '--data', str(self.store.root), 'bridge'],
            input=payload, capture_output=True, timeout=15, env=env)
        data = json.loads(proc.stdout)
        self.assertEqual(data['value']['label'], 'Conta João 日本')

    @unittest.skipIf(os.name == 'nt', 'POSIX modes only')
    def test_existing_data_directory_is_private(self):
        directory = self.root / 'existing'
        directory.mkdir(mode=0o777)
        directory.chmod(0o777)
        m.Store(directory)
        self.assertEqual(directory.stat().st_mode & 0o777, 0o700)

    def test_environment_removes_keys_gateways_and_parent_client_context(self):
        p = self.profile()
        env = m.native_env(p, {'PATH': 'ok', 'OPENAI_API_KEY': 'secret',
            'ANTHROPIC_BASE_URL': 'http://proxy', 'CLAUDECODE': '1',
            'CODEX_HOME': '/old', 'CODEX_API_KEY': 'secret'})
        self.assertEqual(env['CODEX_HOME'], p['home'])
        self.assertEqual(env['PATH'], 'ok')
        self.assertNotIn('OPENAI_API_KEY', env)
        self.assertNotIn('ANTHROPIC_BASE_URL', env)
        self.assertNotIn('CLAUDECODE', env)

    def test_project_gateway_settings_cannot_redirect_native_claude(self):
        self.profile('claude')
        folder = self.cwd / '.claude'
        folder.mkdir()
        (folder / 'settings.json').write_text(json.dumps({'env': {'ANTHROPIC_BASE_URL': 'https://example.invalid'}}))
        j = self.job('claude')
        m.run_job(self.store, j['id'], {'claude': self.fake_client('success')}, timeout=5)
        self.assertEqual(self.store.job(j['id'])['status'], 'failed')
        self.assertIn('provedor', self.store.job(j['id'])['output'])

    def test_only_native_quota_errors_count_as_usage_limit(self):
        self.assertTrue(m.quota_exhausted('codex', {'type': 'turn.failed',
            'error': {'message': "You've hit your usage limit. Try again later."}}))
        self.assertTrue(m.quota_exhausted('claude', {'type': 'assistant', 'error': 'rate_limit',
            'message': {'content': [{'type': 'text', 'text': "You've hit your limit · resets tomorrow"}]}}))
        for event in [
            {'type': 'item.completed', 'item': {'type': 'agent_message', 'text': "You've hit your usage limit"}},
            {'type': 'turn.failed', 'error': {'message': '429 Too Many Requests'}},
            {'type': 'turn.failed', 'error': {'message': 'connection reset'}},
            {'type': 'turn.failed', 'error': {'message': 'invalid auth token'}},
            {'type': 'rate_limit_event', 'rate_limit_info': {'status': 'allowed_warning'}},
            {'type': 'assistant', 'error': 'rate_limit', 'message': {'content': [{'type': 'text', 'text': '429 Too Many Requests'}]}},
        ]:
            self.assertFalse(m.quota_exhausted('codex', event))
            self.assertFalse(m.quota_exhausted('claude', event))

    def test_argv_preserves_model_and_has_no_permission_bypass(self):
        for provider, model in [('codex', 'gpt-native-example'), ('claude', 'claude-native-example')]:
            argv = m.run_args(provider, model, 'hello', None)
            self.assertIn(model, argv)
            self.assertFalse(any('dangerously' in x for x in argv))
            self.assertNotIn('fallback', ' '.join(argv))

    def test_edit_mode_only_preapproves_file_edits(self):
        argv = m.run_args('claude', 'sonnet', 'hello', None, edits=True)
        self.assertEqual(argv[argv.index('--permission-mode') + 1], 'acceptEdits')
        self.assertFalse(any('dangerously' in x or 'bypass' in x.lower() for x in argv))
        self.assertNotIn('--permission-mode', m.run_args('claude', 'sonnet', 'hello', None))
        self.assertIn('workspace-write', m.run_args('codex', 'gpt-x', 'hello', None, edits=True))
        job = self.store.create_job('claude', 'sonnet', str(self.root), 'tarefa', edits=True)
        self.assertEqual(job['edits'], 1)
        self.assertEqual(self.store.create_job('claude', 'sonnet', str(self.root), 'x')['edits'], 0)

    def fake_client(self, mode):
        script = self.root / f'{mode}.py'
        script.write_text('''import json, os, pathlib, sys, time
home = pathlib.Path(os.environ.get('CODEX_HOME') or os.environ['CLAUDE_CONFIG_DIR'])
mode = ''' + repr(mode) + '''
sid = '11111111-1111-4111-8111-111111111111'
resuming = 'resume' in sys.argv or '--resume' in sys.argv
if mode == 'hang':
    time.sleep(30)
if mode == 'claude_quota':
    folder = home / 'projects' / 'project'
    folder.mkdir(parents=True, exist_ok=True)
    if not resuming:
        (folder / (sid + '.jsonl')).write_text(json.dumps({'sessionId':sid})+'\\n')
    else:
        assert (folder / (sid + '.jsonl')).exists(), 'missing Claude transcript'
    print(json.dumps({'type':'system','subtype':'init','session_id':sid}), flush=True)
    if not resuming:
        print(json.dumps({'type':'rate_limit_event','rate_limit_info':{'status':'rejected',
            'rateLimitType':'five_hour','resetsAt':int(time.time())+3600}}), flush=True)
        print(json.dumps({'type':'assistant','error':'rate_limit','message':{'content':[{'type':'text','text':"You've hit your limit"}]}}), flush=True)
        print(json.dumps({'type':'result','is_error':True,'subtype':'error_during_execution'}), flush=True)
        sys.exit(1)
    print(json.dumps({'type':'result','is_error':False,'subtype':'success','result':'Claude resumed'}), flush=True)
    sys.exit(0)
if mode == 'api_key':
    ok = (os.environ.get('CODEX_API_KEY') == 'sk-test-reserva-123'
          and home.parts[-2:] == ('api', 'codex') and not os.environ.get('OPENAI_API_KEY'))
    if not ok:
        print('diag', bool(os.environ.get('CODEX_API_KEY')), home.parts[-2:],
              bool(os.environ.get('OPENAI_API_KEY')), file=sys.stderr, flush=True)
    print(json.dumps({'type':'turn.completed' if ok else 'turn.failed','usage':{}}), flush=True)
    sys.exit(0 if ok else 1)
if mode == 'quota_no_session':
    print(json.dumps({'type':'turn.failed','error':{'message':"You've hit your usage limit"}}), flush=True)
    sys.exit(1)
if resuming:
    assert any(home.rglob('*' + sid + '*.jsonl')), 'missing transcript'
    assert 'ORIGINAL PROMPT' not in sys.argv, 'replayed prompt'
    print(json.dumps({'type':'thread.started','thread_id':sid}), flush=True)
    print(json.dumps({'type':'item.completed','item':{'type':'agent_message','text':'continued safely'}}), flush=True)
    print(json.dumps({'type':'turn.completed','usage':{}}), flush=True)
    sys.exit(0)
if mode == 'success':
    print(json.dumps({'type':'turn.completed','usage':{}}), flush=True)
    sys.exit(0)
if mode == 'success_then_error':
    print(json.dumps({'type':'turn.completed','usage':{}}), flush=True)
    print(json.dumps({'type':'turn.failed','error':{'message':'connection lost'}}), flush=True)
    sys.exit(1)
if mode == 'quota_then_success':
    print(json.dumps({'type':'turn.failed','error':{'message':"You've hit your usage limit"}}), flush=True)
    print(json.dumps({'type':'turn.completed','usage':{}}), flush=True)
    sys.exit(0)
folder = home / 'sessions' / '2026' / '12' / '10'
folder.mkdir(parents=True, exist_ok=True)
(folder / ('rollout-' + sid + '.jsonl')).write_text(json.dumps({'type':'session_meta','payload':{'id':sid}})+'\\n')
print(json.dumps({'type':'thread.started','thread_id':sid}), flush=True)
message = "You've hit your usage limit" if mode == 'quota' else 'connection reset'
print(json.dumps({'type':'turn.failed','error':{'message':message}}), flush=True)
sys.exit(1)
''', encoding='utf-8')
        return [sys.executable, str(script)]

    def job(self, provider='codex'):
        return self.store.create_job(provider, 'native-original-model', str(self.cwd), 'ORIGINAL PROMPT')

    def test_backend_rejects_empty_or_relative_working_directory(self):
        for cwd in ('', '.', None):
            with self.assertRaises(ValueError):
                self.store.create_job('codex', 'native-model', cwd, 'task')

    def test_quota_stops_without_switching_to_another_account(self):
        a, b = self.profile(), self.profile(name='B')
        j = self.job()
        m.run_job(self.store, j['id'], {'codex': self.fake_client('quota')}, timeout=5)
        result = self.store.job(j['id'])
        self.assertEqual(result['status'], 'quota')
        self.assertEqual(result['profile_id'], a['id'])
        self.assertEqual(result['model'], 'native-original-model')
        self.assertEqual(self.store.events(j['id'], 'switch'), [])
        self.assertFalse(any(Path(b['home']).rglob('*.jsonl')))

    def test_claude_quota_stops_without_switching(self):
        a = self.profile('claude')
        self.profile('claude', 'B')
        j = self.job('claude')
        m.run_job(self.store, j['id'], {'claude': self.fake_client('claude_quota')}, timeout=5)
        result = self.store.job(j['id'])
        self.assertEqual(result['status'], 'quota')
        self.assertEqual(result['profile_id'], a['id'])

    def test_network_error_fails_on_active_account(self):
        a, _ = self.profile(), self.profile(name='B')
        j = self.job()
        m.run_job(self.store, j['id'], {'codex': self.fake_client('network')}, timeout=5)
        self.assertEqual(self.store.job(j['id'])['status'], 'failed')
        self.assertEqual(self.store.job(j['id'])['profile_id'], a['id'])

    def test_unsigned_active_profile_stops_before_model_call(self):
        a, b = self.profile(), self.profile(name='B')
        j = self.job()
        with patch.object(m, 'find_cli', return_value=self.fake_client('success')), patch.object(
                m, 'auth_status', side_effect=lambda p, **kw: {'authenticated': p['id'] == b['id']}):
            m.run_job(self.store, j['id'], timeout=5)
        self.assertEqual(self.store.job(j['id'])['status'], 'failed')
        self.assertIsNone(self.store.job(j['id'])['profile_id'])

    def test_only_one_active_account_per_service(self):
        a, b = self.profile(), self.profile(name='B')
        c = self.profile('claude', 'C')
        self.assertTrue(self.store.profile(a['id'])['enabled'])
        self.assertFalse(self.store.profile(b['id'])['enabled'])
        self.assertTrue(self.store.profile(c['id'])['enabled'])
        self.store.update_profile(b['id'], enabled=True)
        self.assertFalse(self.store.profile(a['id'])['enabled'])
        self.assertTrue(self.store.profile(b['id'])['enabled'])
        self.assertTrue(self.store.profile(c['id'])['enabled'])

    def test_legacy_data_keeps_a_single_active_account(self):
        a, b = self.profile(), self.profile(name='B')
        with self.store.db() as db:
            db.execute('UPDATE profiles SET enabled=1')
        m.Store(self.store.root)
        self.assertTrue(self.store.profile(a['id'])['enabled'])
        self.assertFalse(self.store.profile(b['id'])['enabled'])

    def test_reconciles_interrupted_job_without_replaying(self):
        j = self.job()
        self.store.update_job(j['id'], status='running')
        self.store.reconcile()
        self.assertEqual(self.store.job(j['id'])['status'], 'failed')

    def test_no_active_account_stops_and_does_not_switch_providers(self):
        self.profile('claude', 'Different service')
        j = self.job()
        m.run_job(self.store, j['id'], {'codex': self.fake_client('success')}, timeout=5)
        self.assertEqual(self.store.job(j['id'])['status'], 'no_accounts')

    def test_timeout_terminates_only_owned_child(self):
        self.profile()
        j = self.job()
        began = time.monotonic()
        m.run_job(self.store, j['id'], {'codex': self.fake_client('hang')}, timeout=.3)
        self.assertLess(time.monotonic() - began, 5)
        self.assertEqual(self.store.job(j['id'])['status'], 'timeout')

    def test_unread_large_stdin_can_be_cancelled(self):
        self.profile()
        j = self.store.create_job('codex', 'native-model', str(self.cwd), 'x' * 100_000)
        # Bound the test in another process: a blocking write must not freeze the suite.
        runner = self.root / 'large_input.py'
        runner.write_text('import sys; sys.path.insert(0, ' + repr(str(Path(m.__file__).parent)) + '); '
            'import manager as m; m.run_job(m.Store(' + repr(str(self.store.root)) + '), '
            + repr(j['id']) + ', {"codex": ' + repr(self.fake_client('hang')) + '}, timeout=.3)')
        proc = subprocess.Popen([sys.executable, str(runner)])
        try:
            proc.wait(timeout=7)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=3)
            self.fail('Supervisor travou ao escrever para stdin sem leitor')
        self.assertEqual(self.store.job(j['id'])['status'], 'timeout')

    def test_quota_then_success_counts_as_completed(self):
        self.profile()
        j = self.job()
        m.run_job(self.store, j['id'], {'codex': self.fake_client('quota_then_success')}, timeout=5)
        self.assertEqual(self.store.job(j['id'])['status'], 'completed')

    def test_cancel_real_process(self):
        self.profile()
        j = self.job()
        timer = threading.Timer(.3, lambda: self.store.cancel(j['id']))
        timer.start()
        m.run_job(self.store, j['id'], {'codex': self.fake_client('hang')}, timeout=5)
        timer.join()
        self.assertEqual(self.store.job(j['id'])['status'], 'cancelled')

    def test_cannot_run_two_workers(self):
        self.profile()
        j = self.job()
        with m.worker_lock(self.store.root):
            m.run_job(self.store, j['id'], {'codex': self.fake_client('success')}, timeout=5)
        self.assertEqual(self.store.job(j['id'])['status'], 'busy')

    def test_failed_terminal_event_cannot_be_overwritten_by_earlier_success(self):
        self.profile()
        j = self.job()
        m.run_job(self.store, j['id'], {'codex': self.fake_client('success_then_error')}, timeout=5)
        self.assertEqual(self.store.job(j['id'])['status'], 'failed')

    def test_quota_records_when_the_limit_renews(self):
        self.profile('claude')
        j = self.job('claude')
        m.run_job(self.store, j['id'], {'claude': self.fake_client('claude_quota')}, timeout=5)
        result = self.store.job(j['id'])
        self.assertEqual(result['status'], 'quota')
        self.assertAlmostEqual(result['quota_resets_at'], time.time() + 3600, delta=30)
        self.assertEqual(result['session_id'], '11111111-1111-4111-8111-111111111111')

    def test_reset_time_parsing_ignores_implausible_values(self):
        now = 1_800_000_000
        ev = lambda **e: {'type': 'turn.failed', 'error': e}
        self.assertEqual(m.quota_reset_at('codex', ev(message="You've hit your usage limit. "
            'Try again in 2 hours 5 minutes.'), now), now + 7500)
        self.assertEqual(m.quota_reset_at('codex', ev(message='x', resets_in_seconds=60), now), now + 60)
        self.assertEqual(m.quota_reset_at('claude', {'type': 'rate_limit_event',
            'rate_limit_info': {'resetsAt': (now + 10) * 1000}}, now), now + 10)
        self.assertIsNone(m.quota_reset_at('claude', {'type': 'rate_limit_event',
            'rate_limit_info': {'resetsAt': now + 400 * 86400}}, now))
        self.assertIsNone(m.quota_reset_at('codex', ev(message='connection reset'), now))

    def test_resume_continues_the_paused_conversation_on_the_same_account(self):
        a = self.profile('claude')
        first = self.job('claude')
        m.run_job(self.store, first['id'], {'claude': self.fake_client('claude_quota')}, timeout=5)
        sid = self.store.job(first['id'])['session_id']
        again = self.store.create_job('claude', 'native-original-model', str(self.cwd), 'ORIGINAL PROMPT',
            resume_session=sid, resume_profile=a['id'])
        m.run_job(self.store, again['id'], {'claude': self.fake_client('claude_quota')}, timeout=5)
        result = self.store.job(again['id'])
        self.assertEqual(result['status'], 'completed')
        self.assertIn('Retomando a conversa', result['output'])

    def test_resume_on_another_account_starts_fresh_and_never_switches_by_itself(self):
        a = self.profile('claude')
        b = self.profile('claude', 'B')
        first = self.job('claude')
        m.run_job(self.store, first['id'], {'claude': self.fake_client('claude_quota')}, timeout=5)
        sid = self.store.job(first['id'])['session_id']
        # The user activated B by hand; the supervisor does not resume A's conversation there.
        self.store.update_profile(b['id'], enabled=True)
        again = self.store.create_job('claude', 'native-original-model', str(self.cwd), 'ORIGINAL PROMPT',
            resume_session=sid, resume_profile=a['id'])
        m.run_job(self.store, again['id'], {'claude': self.fake_client('claude_quota')}, timeout=5)
        result = self.store.job(again['id'])
        self.assertEqual(result['profile_id'], b['id'])
        self.assertIn('Conta diferente', result['output'])
        self.assertEqual(result['status'], 'quota')

    def test_api_key_reserve_uses_own_home_and_key_only_in_the_child(self):
        self.profile()
        j = self.store.create_job('codex', 'gpt-x', str(self.cwd), 'tarefa', auth_mode='api_key')
        import traceback
        original_log = self.store.log
        traces = []
        def log(jid, kind, text):
            if kind == 'error':
                traces.append(traceback.format_exc())
            return original_log(jid, kind, text)
        with patch.object(self.store, 'log', log):
            m.run_job(self.store, j['id'], {'codex': self.fake_client('api_key')}, timeout=5,
                api_key='sk-test-reserva-123')
        if traces:
            print('TRACE', ''.join(traces), file=sys.stderr)
        result = self.store.job(j['id'])
        self.assertEqual(result['status'], 'completed', result['output'])
        self.assertEqual(result['profile_id'], 'api-codex')
        with self.store.db() as db:
            dump = '\n'.join(str(tuple(r)) for t in ('jobs', 'events') for r in db.execute(f'SELECT * FROM {t}'))
        self.assertNotIn('sk-test-reserva-123', dump)

    def test_api_key_reserve_requires_the_key(self):
        with self.assertRaises(ValueError):
            m.bridge(self.store, {'action': 'run', 'provider': 'codex', 'model': 'gpt-x',
                'cwd': str(self.cwd), 'prompt': 'x', 'auth': 'api_key'})
        with self.assertRaises(ValueError):
            self.store.create_job('codex', 'gpt-x', str(self.cwd), 'x', auth_mode='outra')


class AccountOverviewTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.store = m.Store(Path(self.tmp.name) / 'data')

    def tearDown(self):
        self.tmp.cleanup()

    def test_claude_overview_reads_quota_and_never_returns_tokens(self):
        p = self.store.add_profile('claude', 'TECH')
        home = Path(p['home'])
        (home / '.credentials.json').write_text(json.dumps({'claudeAiOauth': {
            'accessToken': 'SECRET-TOKEN', 'expiresAt': (time.time() + 3600) * 1000,
            'subscriptionType': 'max'}}), encoding='utf-8')
        (home / '.claude.json').write_text(json.dumps({'oauthAccount': {'emailAddress': 'a@b.com'}}), encoding='utf-8')
        seen = {}
        def fetch(url, headers, timeout):
            seen['url'], seen['auth'] = url, headers['Authorization']
            return {'five_hour': {'utilization': 37.0, 'resets_at': '2026-12-12T09:00:00Z'},
                    'seven_day': {'utilization': 12.4, 'resets_at': '2026-12-17T00:00:00Z'}}
        out = m.overview(self.store, fetch=fetch)
        self.assertEqual(seen['url'], m.CLAUDE_USAGE_URL)
        self.assertEqual(seen['auth'], 'Bearer SECRET-TOKEN')
        account = out['accounts'][0]
        self.assertEqual((account['email'], account['plan'], account['active']), ('a@b.com', 'max', True))
        self.assertEqual(account['five_hour']['remaining_percent'], 63)
        self.assertEqual(account['weekly']['remaining_percent'], 88)
        self.assertNotIn('SECRET-TOKEN', json.dumps(out))

    def test_claude_expired_or_missing_login_skips_network(self):
        p = self.store.add_profile('claude', 'Sem login')
        def fetch(*_):
            raise AssertionError('não deve chamar a rede')
        account = m.overview(self.store, fetch=fetch)['accounts'][0]
        self.assertFalse(account['connected'])
        self.assertEqual(account['error'], 'Login necessário')
        (Path(p['home']) / '.credentials.json').write_text(json.dumps({'claudeAiOauth': {
            'accessToken': 'x', 'expiresAt': 1000}}), encoding='utf-8')
        account = m.overview(self.store, fetch=fetch)['accounts'][0]
        self.assertIn('expirada', account['error'])

    def test_codex_overview_uses_backend_windows_then_session_log(self):
        import base64
        p = self.store.add_profile('codex', 'Codex 1')
        home = Path(p['home'])
        claims = base64.urlsafe_b64encode(json.dumps({'email': 'c@d.com',
            'https://api.openai.com/auth': {'chatgpt_plan_type': 'plus'}}).encode()).decode().rstrip('=')
        (home / 'auth.json').write_text(json.dumps({'tokens': {'access_token': 'TOK', 'account_id': 'acc',
            'id_token': f'h.{claims}.s'}}), encoding='utf-8')
        def fetch(url, headers, timeout):
            self.assertEqual(headers['ChatGPT-Account-Id'], 'acc')
            return {'plan_type': 'pro', 'rate_limit': {
                'primary_window': {'used_percent': 20, 'limit_window_seconds': 18000, 'reset_at': 1800000000},
                'secondary_window': {'used_percent': 70, 'limit_window_seconds': 604800, 'reset_after_seconds': 60}}}
        account = m.overview(self.store, fetch=fetch)['accounts'][0]
        self.assertEqual((account['email'], account['plan'], account['source']), ('c@d.com', 'pro', 'api'))
        self.assertEqual((account['five_hour']['remaining_percent'], account['weekly']['remaining_percent']), (80, 30))
        self.assertNotIn('TOK', json.dumps(account))
        sessions = home / 'sessions' / '2026' / '12' / '12'
        sessions.mkdir(parents=True)
        (sessions / 'rollout-x.jsonl').write_text(json.dumps({'type': 'event_msg', 'payload': {
            'type': 'token_count', 'rate_limits': {'primary': {'used_percent': 50, 'window_minutes': 300,
            'resets_at': 1800000000}, 'secondary': {'used_percent': 5, 'window_minutes': 10080}}}}) + '\n',
            encoding='utf-8')
        def offline(*_):
            raise OSError('sem rede')
        account = m.overview(self.store, fetch=offline)['accounts'][0]
        self.assertEqual(account['source'], 'sessao')
        self.assertEqual((account['five_hour']['remaining_percent'], account['weekly']['remaining_percent']), (50, 95))

    def test_overview_reports_last_use_and_does_not_change_active_account(self):
        a = self.store.add_profile('claude', 'A')
        b = self.store.add_profile('claude', 'B')
        cwd = Path(self.tmp.name)
        job = self.store.create_job('claude', 'sonnet', str(cwd), 'oi')
        self.store.update_job(job['id'], profile_id=a['id'], status='quota')
        out = m.overview(self.store, fetch=lambda *_: {})['accounts']
        self.assertEqual([x['active'] for x in out], [True, False])
        self.assertEqual(out[0]['last_status'], 'quota')
        self.assertEqual(out[0]['jobs'], 1)
        self.assertIsNone(out[1]['last_used'])
        self.assertEqual([p['enabled'] for p in self.store.profiles()], [1, 0])
        self.assertEqual(m.bridge(self.store, {'action': 'snapshot'})['profiles'][1]['id'], b['id'])


if __name__ == '__main__':
    unittest.main()
