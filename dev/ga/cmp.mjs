// Render a test window with the WASM build in Node, as the browser page will:
// one Render per worker, each drawing a band of rows. Writes the RGBA result and
// prints timings.
//
//   node cmp.mjs NAME WIDTH HEIGHT SPP WORKERS [STAGE]
import { Worker, isMainThread, parentPort, workerData } from "node:worker_threads";
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { performance } from "node:perf_hooks";

const T = process.env.GA_DIR || new URL(".", import.meta.url).pathname; // holds win/ and pkg-node/
const require = createRequire(import.meta.url);

function load(name) {
  const scene = readFileSync(`${T}/win/${name}.toml`, "utf8");
  const grid = JSON.parse(readFileSync(`${T}/win/${name}.json`, "utf8"));
  const buf = readFileSync(`${T}/win/${name}.f32`);
  const z = new Float32Array(buf.buffer, buf.byteOffset, buf.byteLength / 4);
  const ramp = (key) => {
    const m = scene.match(new RegExp(`^${key} = "([^"]+)"`, "m"));
    return m ? readFileSync(m[1], "utf8") : undefined;
  };
  return { scene, grid, z, land: ramp("land"), sea: ramp("sea") };
}

function make(t2i, d, w, h, spp) {
  const g = d.grid;
  return new t2i.Render(
    d.scene, g.cols, g.rows, d.z, g.cell, g.east, g.north, g.epsg,
    g.nodata ?? NaN, d.land, d.sea, w, h, spp,
  );
}

if (isMainThread) {
  const [name, W, H, SPP, N, stage = "haze"] = process.argv.slice(2);
  const [w, h, spp, n] = [+W, +H, +SPP, +N];
  const t0 = performance.now();
  const bands = [];
  const step = Math.ceil(h / n);
  for (let y0 = 0; y0 < h; y0 += step) bands.push([y0, Math.min(h, y0 + step)]);
  const results = await Promise.all(
    bands.map(
      ([y0, y1]) =>
        new Promise((ok, fail) => {
          const wk = new Worker(new URL(import.meta.url), {
            workerData: { name, w, h, spp, y0, y1, stage },
          });
          wk.once("message", ok);
          wk.once("error", fail);
        }),
    ),
  );
  const wall = performance.now() - t0;
  const out = new Uint8Array(w * h * 4);
  for (const r of results) out.set(new Uint8Array(r.px), r.y0 * w * 4);
  const file = `${T}/cmp/${name}-wasm-${w}x${h}-s${spp}-n${n}-${stage}.rgba`;
  writeFileSync(file, out);
  const setup = Math.max(...results.map((r) => r.setup));
  const render = Math.max(...results.map((r) => r.render));
  console.log(
    JSON.stringify({ name, w, h, spp, workers: n, stage,
      wall_s: +(wall / 1000).toFixed(2), setup_s: +(setup / 1000).toFixed(2),
      slowest_band_s: +(render / 1000).toFixed(2), file }),
  );
} else {
  const { name, w, h, spp, y0, y1, stage } = workerData;
  const t2i = require(`${T}/pkg-node/terrain2image.js`);
  const d = load(name);
  const t0 = performance.now();
  const r = make(t2i, d, w, h, spp);
  const t1 = performance.now();
  const px = r.band(y0, y1, stage);
  const t2 = performance.now();
  parentPort.postMessage({ y0, px: px.buffer, setup: t1 - t0, render: t2 - t1 }, [px.buffer]);
}
