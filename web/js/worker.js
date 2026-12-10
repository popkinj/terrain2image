// One render worker for pool.js: a WebAssembly instance holding one terrain2image
// `Render`, which keeps the DEM's terrain between renders. In a browser this file is the
// worker itself; Node (the test harness) imports it and calls serve() with a port.
//
// Messages from the pool, answered in order:
//   {type: "init", bindings, module}  bindings: URL of wasm-pack's terrain2image.js;
//                                     module: the compiled WebAssembly.Module
//                                     -> {type: "ready"}
//   {type: "dem", dem}                a new DEM window; kept until a band brings a scene
//   {type: "band", id, y0, y1, stage, scene?}
//                                     scene, when the render is new to this worker:
//                                     {scene, land, sea, width, height, spp}
//                                     -> {type: "band", id, y0, y1, rgba, ms, setupMs, rebuilt}
// Any failure -> {type: "error", id, message, fatal}; fatal means the WebAssembly
// instance trapped (a Rust panic) and this worker can't be used again.

export function serve(port) {
  let t2i = null; // the bindings module
  let render = null; // the Render: terrain plus the scene it is set up for
  let dem = null; // a DEM not yet built into a Render
  let fatal = null;

  const handle = {
    async init(m) {
      t2i = await import(m.bindings);
      await t2i.default({ module_or_path: m.module });
      port.postMessage({ type: "ready" });
    },

    dem(m) {
      // Free the old terrain first, so the instance's memory doesn't have to grow.
      render?.free();
      render = null;
      dem = m.dem;
    },

    band(m) {
      const t0 = performance.now();
      let rebuilt = false;
      const s = m.scene;
      if (s && dem) {
        const g = dem;
        render = new t2i.Render(
          s.scene, g.cols, g.rows, g.elevations, g.cell, g.east, g.north,
          g.epsg ?? 0, g.nodata ?? NaN, s.land, s.sea, s.width, s.height, s.spp,
        );
        dem = null;
        rebuilt = true;
      } else if (s && render) {
        rebuilt = render.setScene(s.scene, s.land, s.sea, s.width, s.height, s.spp);
      } else if (!render) {
        throw new Error(s ? "no DEM yet" : "no scene yet");
      }
      const t1 = performance.now();
      const px = render.band(m.y0, m.y1, m.stage);
      const ms = performance.now() - t1;
      port.postMessage(
        { type: "band", id: m.id, y0: m.y0, y1: m.y1, rgba: px.buffer, ms, setupMs: t1 - t0, rebuilt },
        [px.buffer],
      );
    },
  };

  // Handle one message at a time, in order, even while init is still loading.
  let queue = Promise.resolve();
  port.addEventListener("message", ({ data: m }) => {
    queue = queue.then(async () => {
      try {
        if (fatal) throw fatal;
        await handle[m.type](m);
      } catch (e) {
        // A Rust panic traps the instance; nothing in it can be trusted after that.
        if (e instanceof WebAssembly.RuntimeError || m.type === "init") fatal ??= e;
        port.postMessage({ type: "error", id: m.id, message: String(e?.message ?? e), fatal: !!fatal });
      }
    });
  });
}

if (typeof WorkerGlobalScope !== "undefined" && self instanceof WorkerGlobalScope) serve(self);
