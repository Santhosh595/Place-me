#!/usr/bin/env node
/**
 * Node fallback for install-progress-server.py — identical contract.
 *
 * install.sh prefers python3 (present on virtually every Linux/macOS
 * box before Node exists); this zero-dependency node version covers
 * machines where node arrived first. Same files, same endpoints:
 *   GET /              progress page (shared copy below)
 *   GET /progress.json progress file verbatim (or synthesized idle)
 *   GET /log?lines=N   install log tail
 *   GET /health        {"ok":true}
 * Prints http://127.0.0.1:<port>/ once, exits after done/failed+grace.
 */
import { createServer } from "node:http";
import { readFileSync } from "node:fs";
import { createConnection } from "node:net";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const args = process.argv.slice(2);
function arg(name, fallback) {
  const i = args.indexOf(name);
  return i >= 0 && args[i + 1] ? args[i + 1] : fallback;
}
const PROGRESS = arg("--progress", "install-progress.json");
const LOG = arg("--log", "install.log");
const PREFERRED = Number(arg("--port", "3099")) || 3099;
const GRACE_MS = (Number(arg("--grace", "20")) || 20) * 1000;

const HERE = dirname(fileURLToPath(import.meta.url));
let ETA_SRC = "globalThis.__placeMeEta = null;";
try { ETA_SRC = readFileSync(join(HERE, "install-eta.mjs"), "utf8"); } catch {}

const PAGE = `<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Installing Place Me</title>
<style>
:root{color-scheme:dark}*{box-sizing:border-box}
body{margin:0;min-height:100vh;display:grid;place-items:center;background:#0a0a0c;color:#f2f2f2;font-family:system-ui,-apple-system,"Segoe UI",sans-serif;padding:24px 16px}
.card{width:100%;max-width:560px;border:1px solid rgba(255,255,255,.12);background:rgba(0,0,0,.6);box-shadow:0 24px 80px rgba(0,0,0,.6)}
.head{display:flex;justify-content:space-between;border-bottom:1px solid rgba(255,255,255,.1);padding:12px 20px;font-family:ui-monospace,monospace;font-size:11px;letter-spacing:.2em;color:rgba(255,255,255,.5)}
.body{padding:32px 32px 28px;text-align:center}
.pulse{width:56px;height:56px;margin:0 auto;display:grid;place-items:center;border:1px solid rgba(255,255,255,.15);background:rgba(255,255,255,.05)}
.pulse span{width:10px;height:10px;border-radius:999px;background:#fff;animation:ping 1.4s cubic-bezier(0,0,.2,1) infinite}
@keyframes ping{0%{transform:scale(1);opacity:1}75%,100%{transform:scale(2.4);opacity:0}}
h1{font-size:22px;letter-spacing:-.02em;margin:20px 0 0}
#message{margin-top:8px;min-height:22px;font-size:14px;color:rgba(255,255,255,.75)}
#detail{margin-top:4px;font-size:12px;color:rgba(255,255,255,.45);min-height:16px}
.barwrap{margin-top:24px;height:3px;background:rgba(255,255,255,.1)}
#bar{height:100%;width:0%;background:#fff;transition:width .5s ease}
#error{margin-top:16px;font-size:13px;color:#ffb4a2;white-space:pre-wrap}
.steps{margin-top:20px;text-align:left;font-family:ui-monospace,monospace;font-size:11px;color:rgba(255,255,255,.45)}
.steps li{margin:3px 0}.steps li.done{color:rgba(255,255,255,.85)}.steps li.now{color:#fff}
details{margin-top:20px;text-align:left}
summary{cursor:pointer;font-size:12px;color:rgba(255,255,255,.5);font-family:ui-monospace,monospace}
pre#log{margin-top:10px;max-height:220px;overflow:auto;padding:12px;border:1px solid rgba(255,255,255,.1);background:rgba(255,255,255,.03);font-size:11px;line-height:1.5;color:rgba(255,255,255,.65);white-space:pre-wrap}
.foot{margin-top:16px;font-family:ui-monospace,monospace;font-size:11px;color:rgba(255,255,255,.45)}
.speed{margin-top:6px;font-family:ui-monospace,monospace;font-size:11px;color:rgba(255,255,255,.4)}
@media (prefers-reduced-motion:reduce){.pulse span{animation:none}}
</style></head><body>
<div class="card">
<div class="head"><span>INSTALLING</span><span id="meta">…</span></div>
<div class="body">
<div class="pulse"><span></span></div>
<h1 id="title">Place Me is installing</h1>
<p id="message" aria-live="polite">Starting…</p><p id="detail"></p><p id="speed" class="speed" hidden></p>
<div class="barwrap" role="progressbar" aria-valuemin="0" aria-valuemax="100"><div id="bar"></div></div>
<div id="error" hidden></div><ol class="steps" id="steps"></ol>
<details><summary>Live log tail</summary><pre id="log">Waiting for install output…</pre></details>
<p class="foot">Your files stay on this computer. Keep this tab open — it will hand over to Place Me when done.</p>
</div></div>
<script type="module">/*__PM_ETA__*/</script>
<script type="module">
(function(){var startedAtMs=null,etaSamples=[];
function fmt(ms){var s=Math.max(0,Math.floor(ms/1000));var m=Math.floor(s/60);return m>0?(m+"m "+(s%60)+"s"):(s+"s");}
function render(p,logText){var pct=Math.round((p.pct||0)*100);
document.getElementById("bar").style.width=pct+"%";
document.querySelector(".barwrap").setAttribute("aria-valuenow",String(pct));
document.getElementById("message").textContent=p.message||"Installing…";
document.getElementById("detail").textContent=p.detail||"";
if(p.startedAt&&!startedAtMs){var t=Date.parse(p.startedAt);if(!isNaN(t))startedAtMs=t;}
var meta=pct+"% · "+(startedAtMs?fmt(Date.now()-startedAtMs):"0s");
var api=globalThis.__placeMeEta,speedEl=document.getElementById("speed");
var bps=Number(p.networkBps)>0?Number(p.networkBps):0;
if(p.state==="running"){
var pv=Number(p.pct)||0,t=Date.now(),last=etaSamples[etaSamples.length-1];
if(!last||Math.abs(pv-last.pct)>0.0001||t-last.t>3000){etaSamples.push({t:t,pct:pv});if(etaSamples.length>240)etaSamples.shift();}
if(api){var rem=api.estimateRemainingMs(etaSamples,bps,t);if(rem!=null)meta+=" · "+api.formatEta(rem);
if(bps>0){speedEl.textContent="Measured network ~"+api.formatSpeed(bps)+" · ETA adapts to your connection";speedEl.hidden=false;}}
}else{speedEl.hidden=true;}
document.getElementById("meta").textContent=meta;
var e=document.getElementById("error");
if(p.state==="failed"){document.getElementById("title").textContent="Install failed";e.hidden=false;e.textContent=(p.error||"The installer stopped.")+"\\n\\nRe-running the install command is safe.";}
else if(p.state==="done"){document.getElementById("title").textContent="Place Me is ready";document.getElementById("message").textContent=p.message||"Done.";if(p.appUrl)setTimeout(function(){window.location.href=p.appUrl;},1200);}
if(Array.isArray(p.steps)&&p.steps.length){var idx=typeof p.stepIndex==="number"?p.stepIndex:-1;var h="";for(var i=0;i<p.steps.length;i++){var c=i<idx?"done":(i===idx?"now":"");h+='<li class="'+c+'">'+(i<idx?"✓ ":(i===idx?"▸ ":"· "))+p.steps[i]+"</li>";}document.getElementById("steps").innerHTML=h;}
if(typeof logText==="string"&&logText.trim()){var el=document.getElementById("log");el.textContent=logText;el.scrollTop=el.scrollHeight;}}
function tick(){fetch("progress.json",{cache:"no-store"}).then(function(r){return r.json();}).then(function(p){return fetch("log?lines=60",{cache:"no-store"}).then(function(r){return r.text();}).then(function(t){render(p,t);});}).catch(function(){});}
tick();setInterval(tick,1500);})();
</script></body></html>`.replace("/*__PM_ETA__*/", ETA_SRC);

const DEFAULT_STEPS = [
  "System tools (git, compiler)",
  "Node.js",
  "Rust toolchain",
  "Downloading Place Me",
  "Frontend dependencies",
  "Building the backend",
  "Building the frontend",
  "Starting Place Me",
];

function readProgress() {
  try {
    return readFileSync(PROGRESS);
  } catch {
    return Buffer.from(JSON.stringify({
      runId: "install", state: "running", phase: "starting", pct: 0.01,
      message: "Starting the installer…", detail: "", error: "",
      steps: DEFAULT_STEPS, stepIndex: 0, networkBps: 0, startedAt: "", finishedAt: "", appUrl: "",
    }));
  }
}

function readState() {
  try { return JSON.parse(readProgress().toString()).state || ""; } catch { return ""; }
}

function portFree(port) {
  return new Promise((resolve) => {
    const s = createConnection({ port, host: "127.0.0.1" });
    s.once("connect", () => { s.destroy(); resolve(false); });
    s.once("error", () => resolve(true));
  });
}

async function pickPort() {
  for (let p = PREFERRED; p < PREFERRED + 100; p++) {
    if (await portFree(p)) return p;
  }
  throw new Error(`no free port in ${PREFERRED}-${PREFERRED + 99}`);
}

const server = createServer((req, res) => {
  const url = new URL(req.url || "/", "http://127.0.0.1");
  const send = (code, type, body) => {
    res.writeHead(code, { "Content-Type": type, "Cache-Control": "no-store", "Content-Length": Buffer.byteLength(body) });
    res.end(body);
  };
  if (url.pathname === "/health") send(200, "application/json", '{"ok":true}');
  else if (url.pathname === "/" || url.pathname === "/index.html") send(200, "text/html; charset=utf-8", PAGE);
  else if (url.pathname === "/progress.json") send(200, "application/json", readProgress());
  else if (url.pathname === "/log") {
    let n = Number(url.searchParams.get("lines") || 60);
    if (!Number.isFinite(n)) n = 60;
    n = Math.max(1, Math.min(500, Math.floor(n)));
    let text = "";
    try { text = readFileSync(LOG, "utf8"); } catch { text = ""; }
    const rows = text.split("\n");
    send(200, "text/plain; charset=utf-8", rows.slice(-n).join("\n") + (rows.length ? "\n" : ""));
  } else send(404, "text/plain", "not found\n");
});

let finishedSince = null;
const watcher = setInterval(() => {
  const st = readState();
  if (st === "done" || st === "failed") {
    if (finishedSince === null) finishedSince = Date.now();
    else if (Date.now() - finishedSince >= GRACE_MS) {
      clearInterval(watcher);
      server.close(() => process.exit(0));
      setTimeout(() => process.exit(0), 2000).unref();
    }
  } else finishedSince = null;
}, 1000);

process.on("SIGTERM", () => process.exit(0));
process.on("SIGINT", () => process.exit(0));

const port = await pickPort();
server.listen(port, "127.0.0.1", () => {
  console.log(`http://127.0.0.1:${port}/`);
});
