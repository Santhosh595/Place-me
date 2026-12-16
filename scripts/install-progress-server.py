#!/usr/bin/env python3
"""Install progress page server (stdlib only, no build step).

Why this exists: the real frontend doesn't exist until the install
finishes building it, so the existing /download popup can only be
opened afterwards — exactly when the waiting is over. This tiny
server runs from second zero of the install: it serves one animated
page that polls install-progress.json (written atomically by
install.sh, same pattern as update-progress.json) plus the tail of
the install log, so the user sees "downloading / building, still
working, elapsed 2m14s" instead of a silent terminal.

Contract:
  GET /            -> the progress page (HTML)
  GET /progress.json -> the current progress file, verbatim (or a
                        synthesized idle object before the first emit)
  GET /log?lines=N  -> last N lines of the install log (plain text)
  GET /health       -> {"ok": true}

Binds 127.0.0.1 only. Picks the first free port from the requested
one and prints "http://127.0.0.1:<port>/" on stdout (one line) so
install.sh can open the browser at the real address.

Exits when install-progress.json reaches state done/failed AND a
short grace period passed — or immediately on SIGTERM. install.sh
is the owner and kills it; the self-exit is a backstop so a crashed
installer never leaves an orphan server behind.

Usage:
  install-progress-server.py --progress <file> --log <file> [--port N]
"""
import argparse
import json
import os
import signal
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlparse

PAGE = r"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Installing Place Me</title>
<style>
  :root { color-scheme: dark; }
  * { box-sizing: border-box; }
  body {
    margin: 0; min-height: 100vh; display: grid; place-items: center;
    background: #0a0a0c; color: #f2f2f2;
    font-family: system-ui, -apple-system, "Segoe UI", sans-serif;
    padding: 24px 16px;
  }
  .card {
    width: 100%; max-width: 560px; border: 1px solid rgba(255,255,255,.12);
    background: rgba(0,0,0,.6); box-shadow: 0 24px 80px rgba(0,0,0,.6);
  }
  .head {
    display: flex; justify-content: space-between; align-items: center;
    border-bottom: 1px solid rgba(255,255,255,.1); padding: 12px 20px;
    font-family: ui-monospace, monospace; font-size: 11px; letter-spacing: .2em;
    color: rgba(255,255,255,.5);
  }
  .body { padding: 32px 32px 28px; text-align: center; }
  .pulse {
    width: 56px; height: 56px; margin: 0 auto; display: grid; place-items: center;
    border: 1px solid rgba(255,255,255,.15); background: rgba(255,255,255,.05);
  }
  .pulse span {
    width: 10px; height: 10px; border-radius: 999px; background: #fff;
    animation: ping 1.4s cubic-bezier(0,0,.2,1) infinite;
  }
  @keyframes ping { 0% { transform: scale(1); opacity: 1; } 75%, 100% { transform: scale(2.4); opacity: 0; } }
  h1 { font-size: 22px; letter-spacing: -.02em; margin: 20px 0 0; }
  #message { margin-top: 8px; min-height: 22px; font-size: 14px; color: rgba(255,255,255,.75); }
  #detail { margin-top: 4px; font-size: 12px; color: rgba(255,255,255,.45); min-height: 16px; }
  .barwrap { margin-top: 24px; height: 3px; background: rgba(255,255,255,.1); }
  #bar { height: 100%; width: 0%; background: #fff; transition: width .5s ease; }
  #error { margin-top: 16px; font-size: 13px; color: #ffb4a2; white-space: pre-wrap; }
  .steps { margin-top: 20px; text-align: left; font-family: ui-monospace, monospace; font-size: 11px; color: rgba(255,255,255,.45); }
  .steps li { margin: 3px 0; }
  .steps li.done { color: rgba(255,255,255,.85); }
  .steps li.now { color: #fff; }
  details { margin-top: 20px; text-align: left; }
  summary { cursor: pointer; font-size: 12px; color: rgba(255,255,255,.5); font-family: ui-monospace, monospace; }
  pre#log {
    margin-top: 10px; max-height: 220px; overflow: auto; padding: 12px;
    border: 1px solid rgba(255,255,255,.1); background: rgba(255,255,255,.03);
    font-size: 11px; line-height: 1.5; color: rgba(255,255,255,.65); white-space: pre-wrap;
  }
  .foot { margin-top: 16px; font-family: ui-monospace, monospace; font-size: 11px; color: rgba(255,255,255,.45); }
  .speed { margin-top: 6px; font-family: ui-monospace, monospace; font-size: 11px; color: rgba(255,255,255,.4); }
  @media (prefers-reduced-motion: reduce) { .pulse span { animation: none; } }
</style>
</head>
<body>
  <div class="card">
    <div class="head"><span>INSTALLING</span><span id="meta">…</span></div>
    <div class="body">
      <div class="pulse"><span></span></div>
      <h1 id="title">Place Me is installing</h1>
      <p id="message" aria-live="polite">Starting…</p>
      <p id="detail"></p>
      <p id="speed" class="speed" hidden></p>
      <div class="barwrap" role="progressbar" aria-valuemin="0" aria-valuemax="100">
        <div id="bar"></div>
      </div>
      <div id="error" hidden></div>
      <ol class="steps" id="steps"></ol>
      <details>
        <summary>Live log tail</summary>
        <pre id="log">Waiting for install output…</pre>
      </details>
      <p class="foot">Your files stay on this computer. Keep this tab open — it will hand over to Place Me when done.</p>
    </div>
  </div>
<script type="module">/*__PM_ETA__*/</script>
<script type="module">
(function () {
  var startedAtMs = null;
  var etaSamples = [];

  function fmtElapsed(ms) {
    var s = Math.max(0, Math.floor(ms / 1000));
    var m = Math.floor(s / 60);
    return m > 0 ? (m + "m " + (s % 60) + "s") : (s + "s");
  }

  function render(p, logText) {
    var pct = Math.round((p.pct || 0) * 100);
    document.getElementById("bar").style.width = pct + "%";
    document.querySelector(".barwrap").setAttribute("aria-valuenow", String(pct));
    document.getElementById("message").textContent = p.message || "Installing…";
    document.getElementById("detail").textContent = p.detail || "";
    if (p.startedAt && !startedAtMs) {
      var t = Date.parse(p.startedAt);
      if (!isNaN(t)) startedAtMs = t;
    }
    var elapsed = startedAtMs ? fmtElapsed(Date.now() - startedAtMs) : "0s";
    var meta = pct + "% · " + elapsed;
    var api = globalThis.__placeMeEta;
    var speedEl = document.getElementById("speed");
    var bps = Number(p.networkBps) > 0 ? Number(p.networkBps) : 0;
    if (p.state === "running") {
      var pctValue = Number(p.pct) || 0;
      var t = Date.now();
      var last = etaSamples[etaSamples.length - 1];
      if (!last || Math.abs(pctValue - last.pct) > 0.0001 || t - last.t > 3000) {
        etaSamples.push({ t: t, pct: pctValue });
        if (etaSamples.length > 240) etaSamples.shift();
      }
      if (api) {
        var remaining = api.estimateRemainingMs(etaSamples, bps, t);
        if (remaining != null) meta += " · " + api.formatEta(remaining);
        if (bps > 0) {
          speedEl.textContent = "Measured network ~" + api.formatSpeed(bps) + " · ETA adapts to your connection";
          speedEl.hidden = false;
        }
      }
    } else {
      speedEl.hidden = true;
    }
    document.getElementById("meta").textContent = meta;

    var errEl = document.getElementById("error");
    if (p.state === "failed") {
      document.getElementById("title").textContent = "Install failed";
      errEl.hidden = false;
      errEl.textContent = (p.error || "The installer stopped.") + "\n\nThe full log is below. Re-running the install command is safe — completed steps are skipped quickly.";
    } else if (p.state === "done") {
      document.getElementById("title").textContent = "Place Me is ready";
      document.getElementById("message").textContent = p.message || "Done. Opening Place Me…";
      if (p.appUrl) {
        setTimeout(function () { window.location.href = p.appUrl; }, 1200);
      }
    }

    if (Array.isArray(p.steps) && p.steps.length) {
      var idx = typeof p.stepIndex === "number" ? p.stepIndex : -1;
      var html = "";
      for (var i = 0; i < p.steps.length; i++) {
        var cls = i < idx ? "done" : (i === idx ? "now" : "");
        html += '<li class="' + cls + '">' + (i < idx ? "✓ " : (i === idx ? "▸ " : "· ")) + p.steps[i] + "</li>";
      }
      document.getElementById("steps").innerHTML = html;
    }
    if (typeof logText === "string" && logText.trim()) {
      var el = document.getElementById("log");
      el.textContent = logText;
      el.scrollTop = el.scrollHeight;
    }
  }

  function tick() {
    fetch("progress.json", { cache: "no-store" })
      .then(function (r) { return r.json(); })
      .then(function (p) {
        return fetch("log?lines=60", { cache: "no-store" })
          .then(function (r) { return r.text(); })
          .then(function (t) { render(p, t); });
      })
      .catch(function () { /* server restarting/gone: keep last frame, retry */ });
  }
  tick();
  setInterval(tick, 1500);
})();
</script>
</body>
</html>
"""

# The estimator is shared with the unit tests and the node fallback server.
# install.sh fetches this module beside the server when the checkout is not
# there yet; if it is missing the page still renders, just without an ETA.
ETA_CLIENT = Path(__file__).resolve().parent / "install-eta.mjs"
try:
    PAGE = PAGE.replace("/*__PM_ETA__*/", ETA_CLIENT.read_text())
except OSError:
    PAGE = PAGE.replace("/*__PM_ETA__*/", "globalThis.__placeMeEta = null;")

# Step labels mirrored in the progress file by install.sh (single source:
# the JSON steps array). Kept here only as page fallbacks.
DEFAULT_STEPS = [
    "System tools (git, compiler)",
    "Node.js",
    "Rust toolchain",
    "Downloading Place Me",
    "Frontend dependencies",
    "Building the backend",
    "Building the frontend",
    "Starting Place Me",
]


class Server(ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = True


def make_handler(progress_path: Path, log_path: Path):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, fmt, *args):  # keep the install log clean
            pass

        def _send(self, code, content_type, body: bytes):
            self.send_response(code)
            self.send_header("Content-Type", content_type)
            self.send_header("Cache-Control", "no-store")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            parsed = urlparse(self.path)
            if parsed.path == "/health":
                self._send(200, "application/json", b'{"ok":true}')
            elif parsed.path in ("/", "/index.html"):
                self._send(200, "text/html; charset=utf-8", PAGE.encode())
            elif parsed.path == "/progress.json":
                self._send(200, "application/json", read_progress(progress_path))
            elif parsed.path == "/log":
                qs = parse_qs(parsed.query)
                try:
                    n = int(qs.get("lines", ["60"])[0])
                except ValueError:
                    n = 60
                n = max(1, min(n, 500))
                self._send(200, "text/plain; charset=utf-8", read_log_tail(log_path, n).encode(errors="replace"))
            else:
                self._send(404, "text/plain", b"not found\n")

    return Handler


def read_progress(path: Path) -> bytes:
    try:
        return path.read_bytes()
    except OSError:
        idle = {
            "runId": "install",
            "state": "running",
            "phase": "starting",
            "pct": 0.01,
            "message": "Starting the installer…",
            "detail": "",
            "error": "",
            "steps": DEFAULT_STEPS,
            "stepIndex": 0,
            "networkBps": 0,
            "startedAt": "",
            "finishedAt": "",
            "appUrl": "",
        }
        return json.dumps(idle).encode()


def read_log_tail(path: Path, lines: int) -> str:
    try:
        text = path.read_text(errors="replace")
    except OSError:
        return ""
    rows = text.splitlines()
    return "\n".join(rows[-lines:]) + ("\n" if rows else "")


def pick_port(preferred: int) -> int:
    import socket

    for port in range(preferred, preferred + 100):
        with socket.socket() as sock:
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            try:
                sock.bind(("127.0.0.1", port))
            except OSError:
                continue
            return port
    raise SystemExit(f"no free port in {preferred}-{preferred + 99}")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--progress", required=True, help="path to install-progress.json")
    ap.add_argument("--log", required=True, help="path to the install log file")
    ap.add_argument("--port", type=int, default=3099, help="preferred port (default 3099)")
    ap.add_argument("--grace", type=float, default=20.0, help="seconds to keep serving after done/failed")
    args = ap.parse_args()

    progress_path = Path(args.progress)
    log_path = Path(args.log)
    port = pick_port(args.port)
    server = Server(("127.0.0.1", port), make_handler(progress_path, log_path))

    def stop(*_a):
        server.shutdown()

    signal.signal(signal.SIGTERM, stop)
    signal.signal(signal.SIGINT, stop)

    print(f"http://127.0.0.1:{port}/", flush=True)

    finished_since = None
    server.timeout = 1.0
    while True:
        server.handle_request()
        try:
            state = json.loads(read_progress(progress_path)).get("state", "")
        except Exception:
            state = ""
        if state in ("done", "failed"):
            now = time.monotonic()
            if finished_since is None:
                finished_since = now
            elif now - finished_since >= args.grace:
                break
        else:
            finished_since = None
    server.server_close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
