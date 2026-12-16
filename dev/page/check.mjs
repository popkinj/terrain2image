// Drive the playground page in a headless Chrome (its own throwaway profile): open a
// view by its link, wait for the picture, and save the canvas and a zip of its scene
// and elevation (built by archive.js from what the page drew), so the command line can be asked for the same picture.
// With no link, or a link to the still's view, the page must show the still and fetch no
// elevation; the check then asks it to draw. Any other link it draws by itself; the check
// prints which way each link opened.
//
//   python3 tools/dev-serve.py 8010 &
//   node dev/page/check.mjs http://127.0.0.1:8010 OUT_DIR ['#place=rainier&…' …]
//
// Writes OUT_DIR/N.png and N.zip for each link (default: the page's own first view) and
// prints the status line and any page errors. WIDTH=390 HEIGHT=844 sets the window
// (and SHOT=1 also saves a screenshot of the page as N-page.png); SCHEME=light or dark
// sets the colour scheme. Needs google-chrome-stable. compare.sh does the pixel check.
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const [base, out, ...links] = process.argv.slice(2);
if (!links.length) links.push("");
mkdirSync(out, { recursive: true });
const port = 9300 + Math.floor(Math.random() * 500);
const [W, H] = [+(process.env.WIDTH ?? 1440), +(process.env.HEIGHT ?? 1000)];
const chrome = spawn("google-chrome-stable", [
  "--headless=new", `--remote-debugging-port=${port}`, "--no-first-run", `--window-size=${W},${H}`,
  `--user-data-dir=${mkdtempSync(join(tmpdir(), "t2i-chrome-"))}`, "about:blank",
], { stdio: "ignore" });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = false;

try {
  let target;
  for (let i = 0; i < 50 && !target; i++) {
    await sleep(200);
    try {
      target = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === "page");
    } catch {}
  }
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let id = 0;
  const waiting = new Map();
  const errors = [];
  let tiles = 0; // elevation requests the page has made
  ws.onmessage = ({ data }) => {
    const m = JSON.parse(data);
    if (m.id) waiting.get(m.id)?.(m);
    if (m.method === "Network.requestWillBeSent" && m.params.request.url.includes("/Copernicus_DSM_COG_")) tiles++;
    if (m.method === "Runtime.exceptionThrown") errors.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text);
    if (m.method === "Runtime.consoleAPICalled" && m.params.type === "error") errors.push(m.params.args.map((a) => a.description ?? a.value).join(" "));
    if (m.method === "Network.loadingFailed" && !m.params.canceled) errors.push(`failed to load: ${m.params.errorText}`);
  };
  const send = (method, params = {}) =>
    new Promise((r) => { waiting.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
  const js = async (expression) => {
    const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (r.result.exceptionDetails) throw new Error(r.result.exceptionDetails.exception?.description);
    return r.result.result.value;
  };
  await send("Runtime.enable");
  await send("Page.enable");
  await send("Network.enable");
  await send("Emulation.setDeviceMetricsOverride", { width: W, height: H, deviceScaleFactor: 1, mobile: W < 600 });
  if (process.env.SCHEME) {
    await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: process.env.SCHEME }] });
  }

  for (const [n, link] of links.entries()) {
    await send("Page.navigate", { url: "about:blank" });
    const fetchedBefore = tiles;
    await send("Page.navigate", { url: `${base}/${link}` });
    // With no link, or a link to the still's view, the page shows the still and fetches
    // nothing; with a link to any other view it draws that view itself. Wait for the
    // renderer to start and see which; on the still, ask it to draw.
    let started = false;
    for (let i = 0; i < 150 && !started; i++) {
      await sleep(200);
      started = await js(`!!globalThis.terrain2image && !document.getElementById("controls").hidden`);
    }
    await sleep(500);
    const onStill = await js(`document.documentElement.dataset.state === "idle" && !document.documentElement.dataset.drawn`);
    const entry = onStill ? "on the still" : "drawing by itself";
    const wrong = !started ? "RENDERER DID NOT START"
      : onStill && tiles > fetchedBefore ? "FETCHED ELEVATION WHILE SHOWING THE STILL"
      : !link && !onStill ? "DREW BY ITSELF WITH NO LINK" : "";
    if (wrong) {
      failed = true;
      console.log(`== ${n} ${link || "(default view)"}\n${wrong}`);
      continue;
    }
    if (onStill) await js(`terrain2image.draw(), true`);
    let drawn;
    for (let i = 0; i < 900 && !drawn; i++) {
      await sleep(200);
      drawn = await js(`document.documentElement.dataset.state === "idle" && document.documentElement.dataset.drawn`);
    }
    const status = await js(`document.getElementById("status").textContent`);
    const info = await js(`(() => { const l = terrain2image.loaded(); const s = terrain2image.shown();
      return l && s ? l.product + " " + l.cols + " cells of " + l.cell + " m, top " + Math.round(l.top) + " m, " +
        (l.bytes / 1e6).toFixed(1) + " MB in " + l.requests + " requests; link " + location.hash : "nothing drawn"; })()`);
    const scroll = await js(`document.documentElement.scrollWidth > document.documentElement.clientWidth`);
    console.log(`== ${n} ${link || "(default view)"} (opened ${entry})\n${status}\n${info}${scroll ? "\nPAGE SCROLLS SIDEWAYS" : ""}`);
    if (!drawn || drawn === "error") failed = true;
    else {
      const png = await js(`document.getElementById("plate").toDataURL("image/png")`);
      writeFileSync(join(out, `${n}.png`), Buffer.from(png.split(",")[1], "base64"));
      const zip = await js(`import("/dev/page/archive.js").then((m) => new Promise((ok) => { const r = new FileReader();
        r.onload = () => ok(r.result.split(",")[1]); r.readAsDataURL(m.sceneArchive(terrain2image.shown())); }))`);
      writeFileSync(join(out, `${n}.zip`), Buffer.from(zip, "base64"));
    }
    if (process.env.SHOT) {
      const shot = await send("Page.captureScreenshot", { format: "png", captureBeyondViewport: true });
      writeFileSync(join(out, `${n}-page.png`), Buffer.from(shot.result.data, "base64"));
    }
  }
  if (errors.length) {
    failed = true;
    console.log("page errors:\n" + errors.join("\n"));
  }
  ws.close();
} finally {
  chrome.kill();
}
process.exit(failed ? 1 : 0);
