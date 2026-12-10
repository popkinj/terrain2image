// Render the test windows with the WebAssembly build in Node, through the same pool
// (web/js/pool.js), worker (web/js/worker.js) and package (pkg/, wasm-pack --target web)
// the browser uses.
//
//   node cmp.mjs NAME W H SPP WORKERS [STAGE]
//       Start a pool, render once with the terrain still to build (cold), then again
//       (warm). Writes the RGBA to cmp/ and prints a JSON timing line.
//   node cmp.mjs reuse NAME
//       One pool kept through changes of time, camera, size, exaggeration and nodata_fill
//       must draw what a fresh pool and the command line draw for each scene.
//   node cmp.mjs cancel NAME
//       A render superseded part-way resolves as cancelled and delivers no more bands; the
//       one that superseded it, and one after a scene that can't be drawn, match a fresh pool.
//   node cmp.mjs progressive NAME WORKERS
//       A 640x360 1-sample preview, then 1280x720 at 4 samples, on a warm pool.
import { Worker } from "node:worker_threads";
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { fileURLToPath, pathToFileURL } from "node:url";
import { performance } from "node:perf_hooks";
import { createPool } from "../../web/js/pool.js";

const here = fileURLToPath(new URL(".", import.meta.url));
const T = process.env.GA_DIR || here; // holds win/, cmp/ and terrain2image-after
const PKG = process.env.PKG || fileURLToPath(new URL("../../pkg/", import.meta.url));
mkdirSync(`${T}/cmp`, { recursive: true });

function load(name) {
  const scene = readFileSync(`${T}/win/${name}.toml`, "utf8");
  const grid = JSON.parse(readFileSync(`${T}/win/${name}.json`, "utf8"));
  const buf = readFileSync(`${T}/win/${name}.f32`);
  const elevations = new Float32Array(buf.buffer.slice(buf.byteOffset, buf.byteOffset + buf.byteLength));
  const ramp = (key) => {
    const m = scene.match(new RegExp(`^${key} = "([^"]+)"`, "m"));
    return m ? readFileSync(m[1], "utf8") : undefined;
  };
  return { scene, dem: { ...grid, elevations }, land: ramp("land"), sea: ramp("sea") };
}

const nodeSpawn = () => {
  const w = new Worker(new URL("./node-worker.mjs", import.meta.url));
  return {
    postMessage: (m, transfer) => w.postMessage(m, transfer),
    addEventListener: (type, f) =>
      w.on(type, type === "message" ? (data) => f({ data }) : (error) => f({ error })),
    terminate: () => w.terminate(),
  };
};

let module;
async function pool(workers, opts = {}) {
  module ??= await WebAssembly.compile(readFileSync(`${PKG}/terrain2image_bg.wasm`));
  return createPool({
    bindings: pathToFileURL(`${PKG}/terrain2image.js`).href,
    wasm: module, workers, spawn: nodeSpawn, ...opts,
  });
}

async function draw(p, d, w, h, spp, stage = "haze", scene = d.scene) {
  const out = new Uint8Array(w * h * 4);
  const r = await p.render({
    scene, land: d.land, sea: d.sea, width: w, height: h, spp, stage,
    onBand: (b) => out.set(b.rgba, b.y0 * w * 4),
  });
  if (r.cancelled) throw new Error(`render ${r.id} was cancelled`);
  return { ...r, out };
}

const s = (ms) => +(ms / 1000).toFixed(2);
const [mode, ...args] = process.argv.slice(2);

if (mode === "reuse") {
  await reuse(args[0]);
} else if (mode === "cancel") {
  await cancel(args[0]);
} else if (mode === "progressive") {
  await progressive(args[0], +args[1]);
} else {
  await one(mode, ...args);
}

async function one(name, W, H, SPP, N, stage = "haze") {
  const [w, h, spp, n] = [+W, +H, +SPP, +N];
  const d = load(name);
  const t0 = performance.now();
  const p = await pool(n, JSON.parse(process.env.POOL || "{}"));
  const t1 = performance.now();
  p.setDem(d.dem);
  const cold = await draw(p, d, w, h, spp, stage);
  const warm = await draw(p, d, w, h, spp, stage);
  p.terminate();
  const file = `${T}/cmp/${name}-wasm-${w}x${h}-s${spp}-n${n}-${stage}.rgba`;
  writeFileSync(file, cold.out);
  console.log(JSON.stringify({
    name, w, h, spp, workers: n, stage, bands: cold.bands,
    start_s: s(t1 - t0), cold_s: s(cold.ms), cold_setup_s: s(cold.setupMs),
    warm_s: s(warm.ms), warm_setup_s: s(warm.setupMs), warm_rebuilt: warm.rebuilt,
    work_s: s(warm.workMs), warm_same_as_cold: Buffer.compare(cold.out, warm.out) === 0, file,
  }));
}

// The test scene with some of its settings changed.
function variant(text, { time, heading, pitch, distance, exaggeration, nodataFill }) {
  let t = text;
  const set = (key, v) => {
    const re = new RegExp(`^${key} = [-0-9.]+`, "m");
    if (!re.test(t)) throw new Error(`no ${key} in the scene`);
    t = t.replace(re, `${key} = ${v}`);
  };
  if (time) t = t.replace(/^(time = \d{4}-\d\d-\d\dT)\d\d:\d\d/m, `$1${time}`);
  if (heading != null) set("heading", heading);
  if (pitch != null) set("pitch", pitch);
  if (distance != null) set("distance", distance);
  if (exaggeration != null) set("exaggeration", exaggeration);
  if (nodataFill != null) t = `nodata_fill = ${nodataFill}\n${t}`;
  return t;
}

async function reuse(name) {
  const d = load(name);
  const cam = {
    "day-1320": { heading: 215, pitch: 34, distance: 20000 },
    "barkley-sound": { heading: 50, pitch: 34, distance: 48000 },
  }[name];
  const time = { "day-1320": "17:05", "barkley-sound": "18:10" }[name];
  // barkley-sound's nodata cells are open sea off the south-west corner: look that way.
  const sw = { "day-1320": {}, "barkley-sound": { heading: 220 } }[name];
  // Each step: a label, the scene's changes, size and samples.
  const steps = [
    ["as given", {}, 480, 270, 2],
    ["time", { time }, 480, 270, 2],
    ["time+camera", { time, ...cam }, 480, 270, 2],
    ["time+camera, preview size", { time, ...cam }, 320, 180, 1],
    ["exaggeration 2.5", { time, ...cam, exaggeration: 2.5 }, 480, 270, 2],
    ["towards the nodata", sw, 480, 270, 2],
    ["towards the nodata, nodata_fill 500", { ...sw, nodataFill: 500 }, 480, 270, 2],
    ["as given again", {}, 480, 270, 2],
    ["time+camera again", { time, ...cam }, 480, 270, 2],
  ];
  const kept = await pool(3);
  kept.setDem(d.dem);
  let bad = 0;
  for (const [i, [label, change, w, h, spp]] of steps.entries()) {
    const text = variant(d.scene, change);
    const a = await draw(kept, d, w, h, spp, "haze", text);
    const fresh = await pool(3);
    fresh.setDem(d.dem);
    const b = await draw(fresh, d, w, h, spp, "haze", text);
    fresh.terminate();
    const sameFresh = Buffer.compare(a.out, b.out) === 0;
    const base = `${T}/cmp/${name}-reuse-${i}`;
    writeFileSync(`${base}.toml`, text);
    writeFileSync(`${base}.rgba`, a.out);
    execFileSync(`${T}/terrain2image-after`, [`${base}.toml`, "-o", `${base}.png`,
      "--width", w, "--height", h, "--spp", spp].map(String), { stdio: "ignore" });
    let cli;
    try {
      cli = execFileSync("python3", [`${here}/same.py`, `${base}.png`, `${base}.rgba`, w, h].map(String))
        .toString().trim();
    } catch (e) {
      cli = e.stdout.toString().trim();
      bad++;
    }
    if (!sameFresh) bad++;
    console.log(`${name} reuse step ${i} (${label}, ${w}x${h} spp${spp}, terrain ${a.rebuilt ? "rebuilt" : "kept"}): ` +
      `${sameFresh ? "SAME as a fresh pool" : "DIFFERENT from a fresh pool"}; vs CLI ${cli}`);
  }
  kept.terminate();
  const shows = execFileSync("python3", ["-c", `
import sys, numpy as np
from osgeo import gdal
gdal.UseExceptions()
def rd(p):
    ds = gdal.Open(p)
    return np.stack([ds.GetRasterBand(k).ReadAsArray() for k in (1, 2, 3)], -1).astype(int)
a, b = rd(sys.argv[1]), rd(sys.argv[2])
print(int((np.abs(a - b).max(-1) > 0).sum()))`, `${T}/cmp/${name}-reuse-5.png`, `${T}/cmp/${name}-reuse-6.png`]).toString().trim();
  console.log(`${name} reuse: nodata_fill 500 changes ${shows} pixels of the CLI's picture`);
  console.log(`${name} reuse: ${bad === 0 ? "PASS" : `FAIL (${bad})`}`);
  process.exitCode = bad ? 1 : 0;
}

async function progressive(name, n) {
  const d = load(name);
  const p = await pool(n, JSON.parse(process.env.POOL || "{}"));
  p.setDem(d.dem);
  const cold = await draw(p, d, 640, 360, 1);
  const times = [];
  for (const time of ["10:00", "15:30", "19:00"]) {
    const scene = variant(d.scene, { time });
    const pre = await draw(p, d, 640, 360, 1, "haze", scene);
    const ref = await draw(p, d, 1280, 720, 4, "haze", scene);
    times.push({ time, preview_s: s(pre.ms), refine_s: s(ref.ms), rebuilt: pre.rebuilt || ref.rebuilt });
  }
  p.terminate();
  console.log(JSON.stringify({ name, workers: n, cold_preview_s: s(cold.ms), warm: times }));
}

async function cancel(name) {
  const d = load(name);
  const p = await pool(4);
  p.setDem(d.dem);
  const fresh = await pool(4);
  fresh.setDem(d.dem);
  let bad = 0;
  const check = (ok, what) => {
    console.log(`${name} cancel: ${ok ? "ok" : "FAILED"}: ${what}`);
    if (!ok) bad++;
  };

  // A slow render, superseded after 300 ms by a small one at another time of day.
  const b = variant(d.scene, { time: "16:40" });
  let late = 0;
  let superseded = false;
  const slow = p.render({
    scene: d.scene, land: d.land, sea: d.sea, width: 1280, height: 720, spp: 4,
    onBand: () => superseded && late++,
  });
  await new Promise((ok) => setTimeout(ok, 300));
  superseded = true;
  const t0 = performance.now();
  const next = draw(p, d, 480, 270, 2, "haze", b);
  const [ra, rb] = await Promise.all([slow, next]);
  const wait = performance.now() - t0;
  const want = await draw(fresh, d, 480, 270, 2, "haze", b);
  check(ra.cancelled, `the superseded render resolved with cancelled: ${ra.cancelled}`);
  check(late === 0, `bands of the superseded render delivered after it: ${late}`);
  check(Buffer.compare(rb.out, want.out) === 0, `the render that superseded it matches a fresh pool (${s(wait)} s)`);

  // A scene that can't be drawn rejects, and the pool draws the next one as a fresh pool does.
  const outside = d.scene.replace(/^target = .*$/m, "target = { lon = -120.0, lat = 50.0 }");
  const err = await draw(p, d, 480, 270, 2, "haze", outside).then(() => null, (e) => e.message);
  check(err !== null, `a camera target outside the DEM rejects: ${err}`);
  const again = await draw(p, d, 480, 270, 2, "haze", b);
  check(Buffer.compare(again.out, want.out) === 0, "the next render matches a fresh pool");

  // A new DEM part-way through cancels the render; the same DEM again draws as before.
  const slow2 = p.render({ scene: d.scene, land: d.land, sea: d.sea, width: 1280, height: 720, spp: 4 });
  await new Promise((ok) => setTimeout(ok, 200));
  p.setDem(d.dem);
  check((await slow2).cancelled, "setDem cancels the render in progress");
  const cold = await draw(p, d, 480, 270, 2, "haze", b);
  check(cold.rebuilt && Buffer.compare(cold.out, want.out) === 0, "after setDem the terrain is built again and matches");

  p.terminate();
  fresh.terminate();
  console.log(`${name} cancel: ${bad === 0 ? "PASS" : `FAIL (${bad})`}`);
  process.exitCode = bad ? 1 : 0;
}
