// Drive the bare test page in a headless Chrome (its own throwaway profile) through each
// Copernicus place, and save the canvas and the page's log line for each.
//
//   python3 tools/dev-serve.py 8013 &
//   node dev/cop/browser-check.mjs http://127.0.0.1:8013 OUT_DIR [CELLS] [PLACE…]
//
// Writes OUT_DIR/<place>.png and prints the page's log. Needs google-chrome-stable.
// PRODUCT=glo30 picks the 30 m dataset (default glo90); CELL=60 a cell size (default auto).
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const [base, out, cells = "1024", ...only] = process.argv.slice(2);
mkdirSync(out, { recursive: true });
const port = 9300 + Math.floor(Math.random() * 500);
const chrome = spawn("google-chrome-stable", [
  "--headless=new", `--remote-debugging-port=${port}`, "--no-first-run",
  `--user-data-dir=${mkdtempSync(join(tmpdir(), "t2i-chrome-"))}`, "about:blank",
], { stdio: "ignore" });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

try {
  let target;
  for (let i = 0; i < 50 && !target; i++) {
    await sleep(200);
    try {
      const list = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
      target = list.find((t) => t.type === "page");
    } catch {}
  }
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let id = 0;
  const waiting = new Map();
  const errors = [];
  ws.onmessage = ({ data }) => {
    const m = JSON.parse(data);
    if (m.id) waiting.get(m.id)?.(m);
    if (m.method === "Runtime.exceptionThrown") errors.push(m.params.exceptionDetails.text);
  };
  const send = (method, params = {}) =>
    new Promise((r) => { waiting.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
  const js = async (expression) => {
    const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (r.result.exceptionDetails) throw new Error(r.result.exceptionDetails.exception?.description);
    return r.result.result.value;
  };
  const done = async () => {
    for (let i = 0; i < 600; i++) {
      await sleep(200);
      const log = await js(`document.getElementById("log").textContent`);
      if (/^(full|error)/m.test(log)) return log;
    }
    throw new Error("timed out");
  };

  await send("Runtime.enable");
  await send("Page.enable");
  await send("Page.navigate", { url: `${base}/dev/wasm-test/` });
  await done();
  const set = (id, value) => js(`(() => { const s = document.getElementById("${id}");
    s.value = ${JSON.stringify(value)}; s.dispatchEvent(new Event("change")); })()`);
  await set("cells", cells);
  await set("product", process.env.PRODUCT ?? "glo90");
  await set("cell", process.env.CELL ?? "0");
  const places = await js(`[...document.querySelectorAll("#places option")].map((o) => o.value)`);
  for (const place of places) {
    const name = place.slice(4);
    if (only.length && !only.includes(name)) continue;
    await set("preset", place);
    const pending = await js(`document.getElementById("pending").textContent`);
    await js(`(() => { document.getElementById("log").textContent = "";
      document.getElementById("generate").click(); })()`);
    const spinning = await js(`document.getElementById("spinner").classList.contains("on")`);
    const log = await done();
    await sleep(100);
    const stopped = !(await js(`document.getElementById("spinner").classList.contains("on")`));
    console.log(`(before Generate: "${pending}"; spinner on while working: ${spinning}, off after: ${stopped})`);
    console.log(`== ${name}\n${log}`);
    const url = await js(`document.getElementById("c").toDataURL("image/png")`);
    writeFileSync(join(out, `${name.replace(/[^A-Za-z]+/g, "-").toLowerCase()}.png`),
      Buffer.from(url.split(",")[1], "base64"));
    // Warm: move the sun, keeping the DEM.
    await js(`(() => { document.getElementById("log").textContent = "";
      const t = document.getElementById("time"); t.value = 1080;
      t.dispatchEvent(new Event("change")); })()`);
    console.log(`-- 18:00, same window\n${await done()}`);
  }
  if (errors.length) console.log("page errors:", errors);
  ws.close();
} finally {
  chrome.kill();
}
