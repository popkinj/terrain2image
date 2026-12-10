// One render worker: its own WebAssembly instance, drawing the band of rows it is given.
import init, { Render } from "../../pkg/terrain2image.js";

const ready = init();

onmessage = async ({ data: m }) => {
  await ready;
  const t0 = performance.now();
  try {
    const r = new Render(
      m.scene, m.grid.cols, m.grid.rows, new Float32Array(m.z), m.grid.cell,
      m.grid.east, m.grid.north, m.grid.epsg, m.grid.nodata ?? NaN,
      m.land, m.sea, m.width, m.height, m.spp,
    );
    const t1 = performance.now();
    const px = r.band(m.y0, m.y1, m.stage);
    const t2 = performance.now();
    r.free();
    postMessage(
      { id: m.id, y0: m.y0, y1: m.y1, px: px.buffer, setup: t1 - t0, render: t2 - t1 },
      [px.buffer],
    );
  } catch (e) {
    postMessage({ id: m.id, error: String(e) });
  }
};
