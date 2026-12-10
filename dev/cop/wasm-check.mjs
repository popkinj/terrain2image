// Drive the browser's Source (the Node build of the WASM package) from tiles on disk,
// slicing byte ranges out of the files the way the page fetches them, and compare the
// window with the one the native cop_window example wrote.
//
//   node dev/cop/wasm-check.mjs PRODUCT LON LAT HEADING AHEAD CELLS CELL NATIVE_OUT [SEA]
//
// Needs dev/ga/pkg-node (see dev/ga/README.md) and the tiles in dev/cop-cache (cut.sh
// downloads them). NATIVE_OUT.f32 is from cut.sh with the same arguments.
import { readFileSync, existsSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const { Source } = createRequire(import.meta.url)(join(here, "../ga/pkg-node/terrain2image.js"));
const [product, lon, lat, heading, ahead, cells, cell, native, sea] = process.argv.slice(2);
const cache = join(here, "../cop-cache");
const maskFile = join(cache, `absent-${product}.bin`);
const mask = existsSync(maskFile) ? new Uint8Array(readFileSync(maskFile)) : undefined;

const t0 = performance.now();
const src = new Source(product, +lon, +lat, +heading, +ahead, +cells, +cell, mask);
let bytes = 0;
for (let i = 0; i < src.tileCount; i++) {
  const file = join(cache, src.tileKey(i).split("/").pop());
  if (!existsSync(file)) {
    src.setAbsent(i);
    continue;
  }
  const tif = readFileSync(file);
  let n = Source.headerBytes();
  let ranges = src.setHeader(i, tif.subarray(0, n));
  if (ranges.length === 1) ranges = src.setHeader(i, tif.subarray(0, (n = ranges[0])));
  bytes += n;
  for (let k = 0; k < ranges.length; k += 3) {
    const [block, offset, length] = ranges.slice(k, k + 3);
    src.addBlock(i, block, tif.subarray(offset, offset + length));
    bytes += length;
  }
}
const t1 = performance.now();
const z = src.elevations(sea === undefined || sea === "none" ? undefined : +sea);
const t2 = performance.now();

const want = new Float32Array(new Uint8Array(readFileSync(native + ".f32")).buffer);
// The two builds use different sin/cos/sinh libraries, so a cell's longitude can differ
// in its last bit, and once in a while that tips an elevation to the next float32.
let differ = 0;
let worst = 0;
if (z.length !== want.length) throw new Error(`${z.length} cells, native has ${want.length}`);
for (let i = 0; i < z.length; i++) {
  if (!Object.is(z[i], want[i])) differ++;
  worst = Math.max(worst, Math.abs(z[i] - want[i]));
}
console.log(
  `${src.cols} x ${src.rows} cells of ${src.cell} m, EPSG:${src.epsg}, level ${src.level}, ` +
    `${src.tileCount} tiles, ${(bytes / 1e6).toFixed(2)} MB, decode ${(t1 - t0).toFixed(0)} ms, ` +
    `resample ${(t2 - t1).toFixed(0)} ms: ` +
    (differ === 0
      ? "identical to native"
      : `${differ} cells differ from native, by at most ${worst.toExponential(2)} m`),
);
process.exit(worst <= 0.001 ? 0 : 1);
