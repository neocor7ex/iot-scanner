"""Server REST uji (127.0.0.1:8099) untuk IoT Scanner, hanya library standar Python.
Jalankan: python tools/test_rest.py
Endpoint: GET /api/v1/status (JSON), GET /health, GET /secure (butuh Bearer token 'secret'),
POST /api/v1/echo (memantulkan body).
"""
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class H(BaseHTTPRequestHandler):
    def _send(self, code, obj, ctype="application/json"):
        body = json.dumps(obj).encode() if not isinstance(obj, bytes) else obj
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Server", "iot-test/1.0")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path == "/api/v1/status":
            self._send(200, {"device": "gateway-01", "uptime_s": 12345, "sensors": [1, 2, 3]})
        elif self.path == "/health":
            self._send(200, {"ok": True})
        elif self.path == "/secure":
            if self.headers.get("Authorization") == "Bearer secret":
                self._send(200, {"secret": "data"})
            else:
                self._send(401, {"error": "unauthorized"})
        else:
            self._send(404, {"error": "not found"})

    def do_POST(self):
        n = int(self.headers.get("Content-Length", 0))
        data = self.rfile.read(n).decode()
        self._send(200, {"echo": data})

    def log_message(self, *a):
        pass


print("REST test server aktif di http://127.0.0.1:8099")
ThreadingHTTPServer(("127.0.0.1", 8099), H).serve_forever()
