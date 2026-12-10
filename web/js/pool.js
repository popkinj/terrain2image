// A pool of Web Workers rendering terrain2image's WebAssembly build. No UI and no text
// for users: a page makes a pool, gives it a DEM window, and asks for renders.
//
//   const pool = await createPool({ bindings: "pkg/terrain2image.js", workers: 8 });
//   pool.setDem({ cols, rows, cell, east, north, epsg, nodata, elevations });
//   const r = await pool.render({ scene, width: 1280, height: 720, spp: 4,
//                                 onBand: (b) => ctx.putImageData(new ImageData(b.rgba, b.width), 0, b.y0) });
//
// Each worker keeps its terrain between renders, so only a new DEM (or a new
// `exaggeration` or `nodata_fill` in the scene) builds it again. A render is cut into
// many small bands of rows, handed out from a queue as workers come free. A new render
// supersedes the one in progress: its queue is dropped, its promise resolves with
// `cancelled: true`, and bands still in flight for it are thrown away when they come
// back. For a preview then a refinement, await one render and then ask for the next.
// The bands fit together into exactly the picture the command line draws.

/**
 * @param {object} o
 * @param {string|URL} o.bindings  wasm-pack's terrain2image.js (`--target web`), resolved
 *   against the page.
 * @param {string|URL|WebAssembly.Module|BufferSource} [o.wasm]  the compiled module, its
 *   bytes, or its URL; defaults to terrain2image_bg.wasm beside the bindings. It is
 *   compiled once and shared by every worker.
 * @param {number} [o.workers]  defaults to the number of cores, at most 8.
 * @param {number} [o.bandsPerWorker=16]  how finely a render is cut up. Small bands keep
 *   every worker busy to the end (rows of sky are cheap, rows of terrain dear) and let a
 *   superseded render stop sooner.
 * @param {number} [o.inflight=1]  bands handed to each worker at a time.
 * @param {(i: number) => object} [o.spawn]  makes worker i: something with
 *   postMessage(m, transfer), addEventListener("message" | "error", f) and terminate().
 *   Defaults to a module Worker running worker.js.
 */
export async function createPool(o) {
  const base = globalThis.location?.href ?? import.meta.url;
  const bindings = new URL(o.bindings, base).href;
  const module = await compile(o.wasm ?? new URL("terrain2image_bg.wasm", bindings));
  const count = o.workers ?? Math.min(8, globalThis.navigator?.hardwareConcurrency || 4);
  const perWorker = o.bandsPerWorker ?? 16;
  const inflight = o.inflight ?? 1;
  const spawn =
    o.spawn ?? (() => new Worker(new URL("./worker.js", import.meta.url), { type: "module" }));

  let dem = null; // the DEM window, and a number that changes with it
  let demId = 0;
  let job = null; // the render in progress
  let lastId = 0;

  const workers = Array.from({ length: count }, (_, i) => start({ i }));
  await Promise.all(workers.map((w) => w.ready));

  // Start (or restart) a worker; it is ready once its WebAssembly instance is.
  function start(w) {
    Object.assign(w, { port: spawn(w.i), busy: 0, demId: 0, sceneId: 0, up: false });
    w.ready = new Promise((ok, fail) => {
      w.port.addEventListener("message", ({ data: m }) => {
        if (m.type === "ready") {
          w.up = true;
          ok();
          pump();
        } else if (!w.up) fail(new Error(m.message));
        else answer(w, m);
      });
      w.port.addEventListener("error", (e) => fail(e.error ?? new Error(e.message ?? "worker failed")));
    });
    w.port.postMessage({ type: "init", bindings, module });
    return w;
  }

  function answer(w, m) {
    w.busy--;
    const mine = job && m.id === job.id;
    if (m.type === "error") {
      w.sceneId = 0; // set the scene up again next time
      if (m.fatal) {
        w.port.terminate();
        start(w).ready.catch(() => {});
      }
      if (mine) finish(job, new Error(m.message));
    } else if (mine) {
      const j = job;
      j.done++;
      j.setupMs = Math.max(j.setupMs, m.setupMs);
      j.workMs += m.ms;
      j.rebuilt ||= m.rebuilt;
      try {
        j.onBand?.({
          id: j.id, y0: m.y0, y1: m.y1, width: j.width,
          rgba: new Uint8ClampedArray(m.rgba), ms: m.ms,
        });
      } catch (e) {
        if (job === j) finish(j, e);
      }
      if (j.done === j.bands.length && job === j) finish(j);
    }
    pump();
  }

  // Hand out bands of the current render to every worker with room.
  function pump() {
    for (let k = 0; k < inflight; k++) {
      for (const w of workers) {
        if (!job || job.next === job.bands.length) return;
        if (w.up && w.busy <= k) send(w, job, job.bands[job.next++]);
      }
    }
  }

  function send(w, j, [y0, y1]) {
    if (w.demId !== demId) {
      w.port.postMessage({ type: "dem", dem });
      w.demId = demId;
      w.sceneId = 0;
    }
    const m = { type: "band", id: j.id, y0, y1, stage: j.stage };
    if (w.sceneId !== j.id) {
      m.scene = j.scene;
      w.sceneId = j.id;
    }
    w.busy++;
    w.port.postMessage(m);
  }

  function finish(j, err) {
    if (job === j) job = null;
    const t = performance.now() - j.t0;
    if (err) j.fail(err);
    else
      j.ok({
        id: j.id, cancelled: j.done < j.bands.length, width: j.width, height: j.height,
        bands: j.bands.length, ms: t, setupMs: j.setupMs, workMs: j.workMs, rebuilt: j.rebuilt,
      });
  }

  return {
    size: count,

    /**
     * A new DEM window: `cols` x `rows` elevations (a Float32Array, row-major, row 0 the
     * northern edge, not to be changed afterwards) in square cells of `cell` metres;
     * `east` and `north` are the centre of cell (0, 0) in the CRS `epsg` (0 or null for
     * none); `nodata` marks missing cells (null for none). Cancels a render in progress.
     */
    setDem(d) {
      if (!(d.elevations instanceof Float32Array) || d.elevations.length !== d.cols * d.rows) {
        throw new Error("elevations must be a Float32Array of cols x rows");
      }
      if (job) finish(job);
      const { cols, rows, cell, east, north, epsg = 0, nodata = null, elevations } = d;
      dem = { cols, rows, cell, east, north, epsg, nodata, elevations };
      demId++;
    },

    /**
     * Render `scene` (a scene file's TOML; its `dem` and `output.path` are ignored) at
     * `width` x `height` with `spp` samples, up to `stage` (default "haze"). `land` and
     * `sea` are ramp texts, left out for the built-in ones. `onBand` gets each band as
     * it arrives, in any order: {id, y0, y1, width, rgba (Uint8ClampedArray), ms}.
     * Resolves with {id, cancelled, width, height, bands, ms, setupMs, workMs, rebuilt}
     * once every band is in or the render is superseded; rejects if the scene can't be
     * drawn. `bands` overrides how many bands to cut it into.
     */
    render({ scene, land, sea, width, height, spp, stage = "haze", bands, onBand }) {
      if (!dem) return Promise.reject(new Error("no DEM: call setDem first"));
      if (!(width > 0 && height > 0 && spp > 0)) {
        return Promise.reject(new Error("width, height and spp must be given"));
      }
      if (job) finish(job);
      const n = Math.min(height, bands ?? count * perWorker);
      const rows = Math.ceil(height / n);
      const cut = [];
      for (let y0 = 0; y0 < height; y0 += rows) cut.push([y0, Math.min(height, y0 + rows)]);
      return new Promise((ok, fail) => {
        job = {
          id: ++lastId, scene: { scene, land, sea, width, height, spp }, stage, width, height,
          bands: cut, next: 0, done: 0, setupMs: 0, workMs: 0, rebuilt: false,
          onBand, ok, fail, t0: performance.now(),
        };
        pump();
      });
    },

    /** Stop the render in progress, if any (it resolves with `cancelled: true`). */
    cancel() {
      if (job) finish(job);
    },

    terminate() {
      if (job) finish(job);
      for (const w of workers) w.port.terminate();
    },
  };
}

async function compile(wasm) {
  if (wasm instanceof WebAssembly.Module) return wasm;
  if (wasm instanceof ArrayBuffer || ArrayBuffer.isView(wasm)) return WebAssembly.compile(wasm);
  try {
    return await WebAssembly.compileStreaming(fetch(wasm));
  } catch {
    // Served without the application/wasm type.
    return WebAssembly.compile(await (await fetch(wasm)).arrayBuffer());
  }
}
