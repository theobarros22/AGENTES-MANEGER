import io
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


    def test_stream_retries_before_output_with_same_model_and_thinking(self):
        selected = 'nvidia/nemotron-3-ultra-550b-a55b'
        events = []

        def transport(key, body, *, consume_stream, **_):
            self.assertEqual(body['model'], selected)
            self.assertEqual(body['chat_template_kwargs'], {'enable_thinking': True})
            self.assertTrue(body['stream'])
            if key == 'nvapi-primary':
                return 429, '60', None
            consume_stream(io.BytesIO(
                b': heartbeat\r\n\r\n'
                b'data: {"choices":[]}\n\n'
                b'data: {"choices":[{"index":0,\n'
                b'data: "delta":{"reasoning_content":"notes"}}]}\n\n'
                b'data: {"choices":[{"delta":{"content":"answer"}}]}\n\n'
                b'data: [DONE]\n\n'))
            return 200, None, None

        with patch.object(manager, 'nvidia_http', side_effect=transport) as request:
            result = manager.nvidia_bridge(self.store, {
                'action': 'nvidia_run', 'model': selected, 'prompt': 'hello', 'show_reasoning': True,
            }, emit=events.append)
        self.assertEqual(result, {'model': selected, 'label': 'secondary', 'switches': 1})
        self.assertEqual([call.args[0] for call in request.call_args_list], ['nvapi-primary', 'nvapi-secondary'])
        self.assertEqual(events, [{'kind': 'reasoning', 'text': 'notes'}, {'kind': 'answer', 'text': 'answer'}])

    def test_interrupted_stream_keeps_partial_answer_and_never_retries(self):
        events = []

        def transport(_, body, *, consume_stream, **kwargs):
            self.assertEqual(body['chat_template_kwargs'], {'enable_thinking': False})
            consume_stream(io.BytesIO(
                b'data: {"choices":[{"delta":{"reasoning_content":"hidden","content":"partial"}}]}\n\n'))

        with patch.object(manager, 'nvidia_http', side_effect=transport) as request:
            with self.assertRaisesRegex(ValueError, 'antes da confirmação'):
                manager.nvidia_bridge(self.store, {
                    'action': 'nvidia_run', 'model': 'nvidia/nemotron-3-example', 'prompt': 'hello',
                }, emit=events.append)
        request.assert_called_once()
        self.assertEqual(events, [{'kind': 'answer', 'text': 'partial'}])


@unittest.skipUnless(os.name == 'nt', 'requires Windows DPAPI')
class WindowsKeyProtectionTest(unittest.TestCase):
    def test_key_roundtrip(self):
        sample = b'nvapi-local-test-only'
        protected = manager.nvidia_dpapi(sample, True)
        self.assertNotIn(sample, protected)
        self.assertEqual(manager.nvidia_dpapi(protected, False), sample)


if __name__ == '__main__':
    unittest.main()
