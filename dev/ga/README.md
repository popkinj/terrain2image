# GA harness: the fidelity and speed checks behind ../wasm-test/RESULTS.md

Re-run these after any change to the renderer or the WASM band path. Scratch outputs are gitignored.

- `render-all.sh BIN OUT` renders every `scenes/littleearth/*.toml` at `--width 400 --spp 2` and
  writes `OUT/md5.txt`. Pass if `diff baseline-md5.txt OUT/md5.txt` is empty (baseline: `main`
  at 1eef0c2). Needs the gitignored `data` symlink to `~/terrain2image/data` in the worktree.
- `cmp.mjs NAME W H SPP WORKERS [STAGE]` renders a test window in Node with the WASM build split
  into worker bands, writes `cmp/NAME-wasm-….rgba` and prints a JSON timing line. Needs
  `win/NAME.{toml,json,f32}` (from `tools/make-window.py`, scene with absolute paths) and
  `pkg-node/` (`wasm-pack build --target nodejs --no-default-features --features wasm --out-dir dev/ga/pkg-node`).
- `same.py CLI.png WASM.rgba W H` compares the two pixel for pixel (GDAL + numpy).
- `bench.sh` runs the timing matrix (native 1 and 16 threads, WASM 1/4/8 workers) into
  `bench.jsonl`, using `./terrain2image-after` (copy of `target/release/terrain2image`).
