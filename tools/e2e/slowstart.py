#!/usr/bin/env python3
"""A start page that answers after 4 s, logging each request to stdout (finding: no double load)."""
import http.server, sys, time

class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        print(f"REQUEST {self.path} {time.time():.1f}", flush=True)
        if self.path != "/start":
            self.send_response(404); self.end_headers(); return
        time.sleep(4)
        try:
            self.send_response(200); self.send_header("Content-Type", "text/html"); self.end_headers()
            self.wfile.write(b"<title>slow</title>slow start page")
        except BrokenPipeError:
            pass
    def log_message(self, *a): pass

http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1]) if len(sys.argv) > 1 else 8125), H).serve_forever()
