import os
import tempfile
import unittest
from unittest.mock import patch

import manager


class NvidiaProviderTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.store = manager.Store(folder.name)
        self.crypto = patch.object(manager, 'nvidia_dpapi', side_effect=lambda value, _: value[::-1])
        self.crypto.start()
        self.addCleanup(self.crypto.stop)
        for key in ('primary', 'secondary'):
            self.call('add', label=key, key=f'nvapi-{key}')

    def call(self, action, **fields):
        return manager.bridge(self.store, {'action': f'nvidia_{action}', **fields})

    def test_catalog_and_same_model_after_rate_limit(self):
        keys = self.call('list')
        self.assertNotIn('secret', keys[0])
        selected = 'nvidia/example-instruct'
        with patch.object(manager, 'nvidia_http', side_effect=[
            (200, None, {'data': [{'id': selected}]}),
            (429, '3600', None),
            (200, None, {'choices': [{'message': {'content': 'answer'}}]}),
            (200, None, {'choices': [{'message': {'content': 'again'}}]}),
        ]) as transport:
            self.assertEqual(self.call('test', id=keys[0]['id'])['models'], [selected])
            self.assertEqual(self.call('run', model=selected, prompt='hello'), {
                'model': selected, 'label': 'secondary', 'switches': 1, 'output': 'answer',
            })
            self.assertEqual(self.call('run', model=selected, prompt='hello')['switches'], 0)
            attempts = [call.args for call in transport.call_args_list[1:]]
            self.assertEqual([key for key, _ in attempts], ['nvapi-primary', 'nvapi-secondary', 'nvapi-secondary'])
            self.assertEqual([body['model'] for _, body in attempts], [selected] * 3)
            self.assertEqual(self.call('list')[0]['status'], 'limited')

    def test_other_failures_do_not_retry(self):
        for code in (400, 401, 403, 500):
            with self.subTest(code=code):
                with self.store.db() as db:
                    db.execute("UPDATE nvidia_keys SET status='untested'")
                with patch.object(manager, 'nvidia_http', return_value=(code, None, None)) as transport:
                    with self.assertRaises(ValueError):
                        self.call('run', model='nvidia/example', prompt='hello')
                    transport.assert_called_once()


@unittest.skipUnless(os.name == 'nt', 'requires Windows DPAPI')
class WindowsKeyProtectionTest(unittest.TestCase):
    def test_key_roundtrip(self):
        sample = b'nvapi-local-test-only'
        protected = manager.nvidia_dpapi(sample, True)
        self.assertNotIn(sample, protected)
        self.assertEqual(manager.nvidia_dpapi(protected, False), sample)


if __name__ == '__main__':
    unittest.main()
