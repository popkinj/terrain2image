// Elevation for a view, from Copernicus DEM tiles: does the fetching for the WASM
// `Source` (src/wasm_source.rs). No page, no visible text.
//
//   import init, { Source } from "../../pkg/terrain2image.js";
//   import { loadMask, loadWindow } from "./source.js";
//   await init();
//   const mask = await loadMask("/data/cop90-tiles.bin");
//   const win = await loadWindow(Source, { lon, lat, heading, ahead, cells: 1024, cell: 180, sea: -500, mask });
//   // win.elevations, win.cols, win.rows, win.cell, win.east, win.north, win.epsg
//
// Tiles are read from `base` + the tile's key, same-origin: the dev server and the
// CloudFront distribution both pass those paths on to the public buckets.

/** Tile headers already fetched, by URL: a header never changes, and every level needs it. */
const headers = new Map();

/** A product's tile mask, so tiles of open ocean are never asked for. */
export async function loadMask(url, signal) {
  const r = await fetch(url, { signal });
  if (!r.ok) throw new Error(`${url}: HTTP ${r.status}`);
  return new Uint8Array(await r.arrayBuffer());
}

/** Bytes `start` to `start + length - 1` of `url`; null if there is no such file. */
async function range(url, start, length, signal) {
  const r = await fetch(url, { headers: { Range: `bytes=${start}-${start + length - 1}` }, signal });
  if (r.status === 404 || r.status === 403) return null;
  if (!r.ok) throw new Error(`${url}: HTTP ${r.status}`);
  const bytes = new Uint8Array(await r.arrayBuffer());
  // A server that ignores Range sends the whole file with a 200.
  return r.status === 206 ? bytes : bytes.subarray(start, start + length);
}

/**
 * Build the window for a view.
 *
 * `Source` is the class from the WASM package. Options: `product` ("glo90"), `lon`,
 * `lat`, `heading` (0), `ahead` (0), `cells`, `cell`, `sea` (elevation given to sea
 * cells; leave out to keep 0), `mask` (from loadMask), `base` (URL prefix, ""),
 * `concurrency` (6 requests at once), `signal` (an AbortSignal) and
 * `onProgress({ done, total, bytes })`, called as blocks arrive.
 *
 * Resolves to `{ elevations, cols, rows, cell, east, north, epsg, level, tiles, requests,
 * bytes }`, where `bytes` and `requests` count what was fetched for this window.
 */
export async function loadWindow(Source, opts) {
  const {
    product = "glo90", lon, lat, heading = 0, ahead = 0, cells, cell, sea, mask,
    base = "", concurrency = 6, signal, onProgress,
  } = opts;
  const src = new Source(product, lon, lat, heading, ahead, cells, cell, mask);
  try {
    let bytes = 0;
    let requests = 0;
    const fetched = async (url, start, length) => {
      const b = await range(url, start, length, signal);
      requests++;
      if (b) bytes += b.length;
      return b;
    };

    // Headers first, to learn which blocks to fetch.
    const jobs = [];
    await pool(concurrency, src.tileCount, async (i) => {
      const url = `${base}/${src.tileKey(i)}`;
      let head = headers.get(url);
      if (head === undefined) {
        head = await fetched(url, 0, Source.headerBytes());
        headers.set(url, head);
      }
      if (head === null) return src.setAbsent(i);
      let ranges = src.setHeader(i, head);
      if (ranges.length === 1) {
        head = await fetched(url, 0, ranges[0]);
        headers.set(url, head);
        ranges = src.setHeader(i, head);
      }
      for (let k = 0; k < ranges.length; k += 3) {
        jobs.push({ i, url, block: ranges[k], offset: ranges[k + 1], length: ranges[k + 2] });
      }
    });

    let done = 0;
    await pool(concurrency, jobs.length, async (n) => {
      const j = jobs[n];
      const b = await fetched(j.url, j.offset, j.length);
      if (!b) throw new Error(`${j.url}: the tile disappeared`);
      src.addBlock(j.i, j.block, b);
      onProgress?.({ done: ++done, total: jobs.length, bytes });
    });

    return {
      elevations: src.elevations(sea),
      cols: src.cols, rows: src.rows, cell: src.cell,
      east: src.east, north: src.north, epsg: src.epsg,
      level: src.level, tiles: src.tileCount, requests, bytes,
    };
  } finally {
    src.free();
  }
}

/** Run `work(0..count-1)`, at most `limit` at a time; the first failure stops the rest. */
async function pool(limit, count, work) {
  let next = 0;
  const run = async () => {
    while (next < count) await work(next++);
  };
  await Promise.all(Array.from({ length: Math.min(limit, count) }, run));
}
