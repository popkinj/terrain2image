// The page's fetch path, end to end, in Node: web/js/source.js reading tiles through
// tools/dev-serve.py, compared with the window the native cop_window example cut.
//
//   python3 tools/dev-serve.py 8013 &
//   node dev/cop/fetch-check.mjs http://127.0.0.1:8013 MASK.bin LON LAT HEADING AHEAD CELLS CELL NATIVE_OUT [SEA]
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { loadWindow } from "../../web/js/source.js";

const here = dirname(fileURLToPath(import.meta.url));
const { Source } = createRequire(import.meta.url)(join(here, "../ga/pkg-node/terrain2image.js"));
const [base, maskFile, lon, lat, heading, ahead, cells, cell, native, sea] = process.argv.slice(2);
const mask = new Uint8Array(readFileSync(maskFile));

for (const pass of ["cold", "again"]) {
  const t0 = performance.now();
  const w = await loadWindow(Source, {
    lon: +lon, lat: +lat, heading: +heading, ahead: +ahead, cells: +cells, cell: +cell,
    sea: sea === undefined || sea === "none" ? undefined : +sea, mask, base,
  });
  const ms = performance.now() - t0;
  const want = new Float32Array(new Uint8Array(readFileSync(native + ".f32")).buffer);
  let worst = w.elevations.length === want.length ? 0 : Infinity;
  for (let i = 0; i < want.length; i++) worst = Math.max(worst, Math.abs(w.elevations[i] - want[i]));
  console.log(
    `${pass}: ${w.cols} x ${w.rows} of ${w.cell} m, level ${w.level}, ${w.tiles} tiles, ` +
      `${w.requests} requests, ${(w.bytes / 1e6).toFixed(2)} MB, ${(ms / 1e3).toFixed(2)} s, ` +
      `largest difference from native ${worst.toExponential(1)} m`,
  );
  if (!(worst <= 0.001)) process.exitCode = 1;
}
