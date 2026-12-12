#!/usr/bin/env python3
"""Telegram Bot API + ntfy simulados, para testar os avisos no celular sem credenciais.

    python3 scripts/notifications-mock.py --port 8099 --log /tmp/avisos.jsonl

Telegram: aponte o app com ABV_TELEGRAM_API_BASE=http://127.0.0.1:8099/telegram
          (aceita qualquer token no formato certo; getMe, getUpdates e sendMessage).
ntfy:     use http://127.0.0.1:8099/ntfy como servidor na tela de avisos.
GET /     mostra as mensagens recebidas como um celular (para conferir o texto).
"""
import argparse, html, json, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

received = []


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def _send(self, code, body, ctype="application/json"):
        data = body.encode() if isinstance(body, str) else json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self.path == "/messages":
            return self._send(200, received)
        items = "".join(
            f'<div class="msg"><div class="via">{html.escape(m["channel"])} · {time.strftime("%H:%M", time.localtime(m["at"]))}</div>'
            f'<div class="t">{html.escape(m["title"])}</div><div class="b">{html.escape(m["body"])}</div></div>'
            for m in received
        )
        page = f"""<!doctype html><meta charset=utf-8><title>Celular simulado</title>
<style>body{{margin:0;background:#0f1011;font:15px system-ui,sans-serif;color:#e8e6e3;display:flex;justify-content:center;padding:24px}}
.phone{{width:380px;border:1px solid #3a3e41;border-radius:28px;padding:18px;background:#181a1b}}
h1{{font-size:14px;color:#a8a095;margin:4px 6px 14px;font-weight:500}}
.msg{{background:#232627;border-radius:14px;padding:10px 12px;margin:8px 0}}.via{{font-size:11px;color:#8c8273}}
.t{{font-weight:600;margin:2px 0 4px}}.b{{white-space:pre-line;color:#cfcac2;font-size:14px}}</style>
<div class=phone><h1>Celular simulado — {len(received)} avisos</h1>{items}</div>"""
        self._send(200, page, "text/html; charset=utf-8")

    def do_POST(self):
        n = int(self.headers.get("Content-Length") or 0)
        try:
            body = json.loads(self.rfile.read(n) or b"{}")
        except ValueError:
            body = {}
        parts = self.path.strip("/").split("/")
        if parts[0] == "telegram" and len(parts) == 3 and parts[1].startswith("bot"):
            method = parts[2]
            if method == "getMe":
                return self._send(200, {"ok": True, "result": {"username": "meu_agentes_bot"}})
            if method == "getUpdates":
                return self._send(200, {"ok": True, "result": [
                    {"update_id": 1, "message": {"chat": {"id": 987654321, "first_name": "Teo", "type": "private"}}}]})
            if method == "sendMessage":
                text = body.get("text", "")
                title, _, rest = text.partition("\n\n")
                self._record("Telegram", title, rest, body)
                return self._send(200, {"ok": True, "result": {"message_id": len(received)}})
            return self._send(404, {"ok": False, "description": "Not Found"})
        if parts[0] == "ntfy":
            self._record("ntfy", body.get("title", ""), body.get("message", ""), body)
            return self._send(200, {"id": str(len(received)), "event": "message"})
        self._send(404, {"error": "not found"})

    def _record(self, channel, title, body, raw):
        m = {"at": time.time(), "channel": channel, "title": title, "body": body, "raw": raw}
        received.append(m)
        if self.server.log:
            with open(self.server.log, "a", encoding="utf-8") as f:
                f.write(json.dumps(m, ensure_ascii=False) + "\n")


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=8099)
    ap.add_argument("--log")
    a = ap.parse_args()
    srv = ThreadingHTTPServer(("127.0.0.1", a.port), Handler)
    srv.log = a.log
    print(f"simulador em http://127.0.0.1:{a.port}", flush=True)
    srv.serve_forever()
