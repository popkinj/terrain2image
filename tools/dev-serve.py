#!/usr/bin/env python3
"""Local dev server for the browser playground.

  python3 tools/dev-serve.py [port]        (default 8010, bound to 127.0.0.1)

- Serves the repo root as static files (.wasm as application/wasm).
- Proxies Copernicus DEM tile requests same-origin, mirroring the extra
  CloudFront origins used in production (the buckets send no CORS header):
      /Copernicus_DSM_COG_30_*  ->  https://copernicus-dem-90m.s3.amazonaws.com  (GLO-90)
      /Copernicus_DSM_COG_10_*  ->  https://copernicus-dem-30m.s3.amazonaws.com  (GLO-30)
  (the number in the key is the pixel size in arc-seconds: 30" = 90 m, 10" = 30 m).
  Range is passed through; the upstream status (206, 404, ...) is returned as is.
"""
import http.server
import os
import sys
import urllib.error
import urllib.request

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 8010
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

UPSTREAMS = {
    "/Copernicus_DSM_COG_30_": "https://copernicus-dem-90m.s3.amazonaws.com",
    "/Copernicus_DSM_COG_10_": "https://copernicus-dem-30m.s3.amazonaws.com",
}
# Request headers forwarded upstream.
FORWARD_REQ = ("Range", "If-None-Match", "If-Modified-Since", "If-Range")
# Response headers copied back (hop-by-hop and CORS-irrelevant ones are dropped).
FORWARD_RESP = ("Content-Type", "Content-Length", "Content-Range", "Accept-Ranges",
                "ETag", "Last-Modified")


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *a, **k):
        return None


OPENER = urllib.request.build_opener(NoRedirect)


class Handler(http.server.SimpleHTTPRequestHandler):
    extensions_map = {**http.server.SimpleHTTPRequestHandler.extensions_map,
                      ".wasm": "application/wasm", ".js": "text/javascript",
                      ".mjs": "text/javascript"}

    def __init__(self, *a, **k):
        super().__init__(*a, directory=ROOT, **k)

    def _upstream(self):
        path = self.path
        for prefix, base in UPSTREAMS.items():
            if path.startswith(prefix):
                return base + path
        return None

    def _proxy(self, method):
        url = self._upstream()
        req = urllib.request.Request(url, method=method)
        for h in FORWARD_REQ:
            if self.headers.get(h):
                req.add_header(h, self.headers[h])
        try:
            resp = OPENER.open(req, timeout=60)
        except urllib.error.HTTPError as e:
            resp = e  # 206/304/403/404 etc. keep their status
        except Exception as e:  # network failure
            self.send_error(502, f"upstream error: {e}")
            return
        self.send_response(resp.status if hasattr(resp, "status") else resp.code)
        for h in FORWARD_RESP:
            v = resp.headers.get(h)
            if v:
                self.send_header(h, v)
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        if method != "HEAD":
            try:
                while True:
                    chunk = resp.read(65536)
                    if not chunk:
                        break
                    self.wfile.write(chunk)
            except (BrokenPipeError, ConnectionResetError):
                pass
        resp.close()

    def do_GET(self):
        if self._upstream():
            return self._proxy("GET")
        super().do_GET()

    def do_HEAD(self):
        if self._upstream():
            return self._proxy("HEAD")
        super().do_HEAD()

    def end_headers(self):
        # Always revalidate: this is a dev server.
        if not self.path.startswith("/Copernicus_DSM_COG_"):
            self.send_header("Cache-Control", "no-cache")
        super().end_headers()


if __name__ == "__main__":
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", PORT), Handler)
    srv.daemon_threads = True
    print(f"Serving {ROOT}\n  http://127.0.0.1:{PORT}/\nCtrl+C to stop")
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
