# GA harness: the fidelity and speed checks behind ../wasm-test/RESULTS.md

Re-run these after any change to the renderer, the WASM build or the worker pool. Scratch outputs are gitignored.

- `render-all.sh BIN OUT` renders every `scenes/littleearth/*.toml` at `--width 400 --spp 2` and
  writes `OUT/md5.txt`. Pass if `diff baseline-md5.txt OUT/md5.txt` is empty (baseline: `main`
  at 1eef0c2). Needs the gitignored `data` symlink to `~/terrain2image/data` in the worktree.
- `cmp.mjs` renders a test window in Node through `web/js/pool.js` and `web/js/worker.js` (via
  `node-worker.mjs`), the same pool, worker and package the browser uses. Needs
  `win/NAME.{toml,json,f32}` (from `tools/make-window.py`, scene with absolute paths; day-1320 is
  `--cells 2048 --cell 20 --ahead 6000`, barkley-sound `--cells 2048 --cell 40 --ahead 10000`)
  and `pkg/` at the repository root (`wasm-pack build --target web --no-default-features --features wasm`).
  - `cmp.mjs NAME W H SPP WORKERS [STAGE]` starts a pool, renders once with the terrain still to
    build (cold) and once more (warm), writes `cmp/NAME-wasm-….rgba` and prints a JSON timing line.
    `POOL='{"bandsPerWorker":16,"inflight":1}'` passes options to the pool.
  - `cmp.mjs reuse NAME` keeps one pool through changes of time, camera, output size,
    exaggeration and `nodata_fill`, and checks each render against a fresh pool and the CLI
    (`./terrain2image-after`). Prints PASS or FAIL.
  - `cmp.mjs cancel NAME` supersedes a render part-way, asks for a scene that can't be drawn, and
    sets the DEM part-way through a render; each later render must match a fresh pool.
  - `cmp.mjs progressive NAME WORKERS` times a 640×360 1-sample preview then 1280×720 at 4
    samples on a warm pool, at three times of day.
- `same.py CLI.png WASM.rgba W H` compares the two pixel for pixel (GDAL + numpy).
- `bench.sh` runs the timing matrix (native 1, 8 and 16 threads; WASM 1/4/8 workers, cold and
  warm) into `bench.jsonl`, the progressive timings into `progressive.jsonl`, and the identity and
  reuse checks into `identity.txt`, using `./terrain2image-after` (copy of
  `target/release/terrain2image`). Other work on the machine skews the times: it logs the load
  average before and after.
