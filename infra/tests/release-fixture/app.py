import http.server
import os
import socket

data = os.environ.get("IROH_DATA_DIR", "/data/iroh")
os.makedirs(data, exist_ok=True)
for name in ("secret.key", "tickets.sqlite3"):
    path = os.path.join(data, name)
    if not os.path.exists(path):
        with open(path, "w", encoding="utf-8") as handle:
            handle.write("fixture\n")

udp_port = os.environ.get("IROH_BIND_PORT")
if udp_port:
    udp = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    udp.bind(("0.0.0.0", int(udp_port)))

port = int(os.environ.get("SERVE_PORT", "3000"))


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        status = 401 if self.path.startswith("/api/") else 200
        body = b"{}"
        self.send_response(status)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


http.server.HTTPServer(("127.0.0.1", port), Handler).serve_forever()
