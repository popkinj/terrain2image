# GA: speed and fidelity of the WebAssembly build (2026-12-10)

Written on the `wasm-playground` branch, since merged into `main`. This is the record of the
first browser build; the page that shipped is in `web/` and its checks are in `dev/page/`.
Measured on sol (16 cores). Nothing here was tried on a laptop or a phone.

## What changed

- `src/lib.rs`: the modules become a library. `Job` is the one place a render is set up,
  so the CLI and the browser can't drift apart.
- `src/main.rs`: a thin CLI over `Job`. Same flags, same output.
- `src/render.rs`: `render_rows(y0, y1)` draws a band of rows on one thread. `render()`
  (rayon) is behind the `cli` feature. `dither8_from(…, offset)` dithers a band exactly as
  those rows dither in a whole picture.
- `src/dem.rs`: `Dem::from_grid(…)` takes elevations already in memory, with the same nodata
  fill as `Dem::open`. Reading GeoTIFFs is behind `cli`.
- `src/scene.rs`: `Scene::parse(&str)`.
- `src/wasm.rs` (feature `wasm`): `new Render(scene, cols, rows, elevations, cell, east,
  north, epsg, nodata, land?, sea?, width, height, spp)` and `render.band(y0, y1, stage)`,
  which returns RGBA.
- `Cargo.toml`: features `cli` (default) and `wasm`. Build the browser package with
  `wasm-pack build --target web --no-default-features --features wasm`:
  `pkg/terrain2image_bg.wasm` is 425 KB, 167 KB gzipped.
- `tools/make-window.py`: cuts a square window of a scene's DEM as a GeoTIFF (for the CLI)
  plus raw float32 and JSON (for the browser), all holding the same elevations.
- `dev/wasm-test/`: the bare test page (below). Its `data/` is gitignored.

Checks: `cargo test` 14/14 passed. `cargo clippy` is clean for both the native and the
wasm32 builds. `cargo fmt --check` passes.

## Fidelity

### 1. The refactor changed no pixels

Every `scenes/littleearth/*.toml` scene was rendered at `--width 400 --spp 2` by the binary
from `main` (1eef0c2) and by this branch. The second column is the md5, the same for both:

```
ballenas-above       d100058f2a790dfd998c1a231dbf936f  same
ballenas-multibeam   b1b08d24bec0d4d6837bece1f1605094  same
barkley-drained      dbe915ee86de9e9dfe3a82103918cfe1  same
barkley-sound        1f6266d28a220e206d1dc6fe8f326e49  same
blog-night           a00306366754d8432d98c82e9455bd1f  same
blog-paper           7ecd4302eab620f915517f7b7fd4c49a  same
clayoquot-night      62a1f3856b8925137c15d1617fd3b7a5  same
day-0545             b6015bcd264e31bf62e892632c3e4d82  same
day-0815             8a373e1180cc8da9b8347983bb77de8c  same
day-1320             d75b8454f4f61fab9c5d81415251bdd3  same
day-2045             3c87c55796fbbb0a323886c00b7aca64  same
denman-hornby        6c9bf0cd0ae4e642b5b129d5b09f0e42  same
gabriola-above       b6f87ec50350fa5ca9caa9a95eb7cf0b  same
gabriola-riso        5eaa3dc3138832078d3fac0feb71aeae  same
home-night           22a6c251a6a7a481c2b1d0d4e6455c23  same
home-paper           f77674bf7de5db4d15686d79cce123dd  same
long-beach-sunset    32fb583cc8576d9d83a36c91396965c2  same
nanaimo-qualicum     f52f048191987157554e86132db9baf1  same
profile-night        f9a9c7d7b711ed0539af0c99cf8a5ce5  same
profile-paper        481f8f9f9220d1e6c66edcace430fdb6  same
strathcona           b6605d010075699a417ce75eccc9126a  same
work-night           6eade51735def902eb88d8247eac7406  same
work-paper           83e0e7557ba6380fcbd9280e0c994189  same
```

### 2. WASM bands and the CLI give the same pixels

The comparison: the same test window rendered by the CLI and by the WASM build in Node,
split into worker bands. 16 of 16 checks were identical, with 0 pixels different:

```
day-1320 640x360 spp1: IDENTICAL: 0 of 230400 pixels differ, max 0
day-1320 1280x720 spp4: IDENTICAL: 0 of 921600 pixels differ, max 0
day-1320 1600x900 spp16: IDENTICAL: 0 of 1440000 pixels differ, max 0
day-1320 stage=colour: IDENTICAL: 0 of 129600 pixels differ, max 0
day-1320 stage=sun: IDENTICAL: 0 of 129600 pixels differ, max 0
day-1320 stage=shadows: IDENTICAL: 0 of 129600 pixels differ, max 0
day-1320 stage=sky: IDENTICAL: 0 of 129600 pixels differ, max 0
day-1320 stage=water: IDENTICAL: 0 of 129600 pixels differ, max 0
barkley-sound 640x360 spp1: IDENTICAL: 0 of 230400 pixels differ, max 0
barkley-sound 1280x720 spp4: IDENTICAL: 0 of 921600 pixels differ, max 0
barkley-sound 1600x900 spp16: IDENTICAL: 0 of 1440000 pixels differ, max 0
barkley-sound stage=colour: IDENTICAL: 0 of 129600 pixels differ, max 0
barkley-sound stage=sun: IDENTICAL: 0 of 129600 pixels differ, max 0
barkley-sound stage=shadows: IDENTICAL: 0 of 129600 pixels differ, max 0
barkley-sound stage=sky: IDENTICAL: 0 of 129600 pixels differ, max 0
barkley-sound stage=water: IDENTICAL: 0 of 129600 pixels differ, max 0
```

The size checks used 4 workers; the stage checks used 3 workers at 480×270, 2 samples.

### 3. In Chrome, the canvas matches the CLI

`/dev/wasm-test/` drew day-1320 at 1280×720, 4 samples, with 4 workers. The canvas pixels
(read back with `getImageData`) have the same FNV-1a checksum and byte sum as the CLI's PNG
of the same window: 881524693 and 596682118 over 3,686,400 bytes.

## Speed

Test windows are 2048×2048 cells: day-1320 at 20 m from `central-island.tif`, and
barkley-sound at 40 m from `topobathy_vi.tif`. "wall" is the whole render: starting the
workers, setting up, and drawing. In Node, which runs the same V8 engine as Chrome.

```
day-1320       640x360   spp 1   native,  1 threads      0.7 s
day-1320       640x360   spp 1   native, 16 threads      0.1 s
day-1320       640x360   spp 1   wasm, 1 workers        0.85 s   (setup 0.12 s, slowest band 0.71 s)
day-1320       640x360   spp 1   wasm, 4 workers        0.63 s   (setup 0.38 s, slowest band 0.23 s)
day-1320       640x360   spp 1   wasm, 8 workers        0.97 s   (setup 0.8 s, slowest band 0.12 s)
day-1320       1280x720  spp 4   native,  1 threads      9.4 s
day-1320       1280x720  spp 4   native, 16 threads      1.0 s
day-1320       1280x720  spp 4   wasm, 1 workers       10.38 s   (setup 0.11 s, slowest band 10.24 s)
day-1320       1280x720  spp 4   wasm, 4 workers        3.72 s   (setup 0.43 s, slowest band 3.27 s)
day-1320       1280x720  spp 4   wasm, 8 workers        2.63 s   (setup 0.8 s, slowest band 1.79 s)
day-1320       1600x900  spp 16  native,  1 threads     57.4 s
day-1320       1600x900  spp 16  native, 16 threads      5.4 s
day-1320       1600x900  spp 16  wasm, 4 workers          21 s   (setup 0.65 s, slowest band 20.33 s)
day-1320       1600x900  spp 16  wasm, 8 workers       11.63 s   (setup 0.81 s, slowest band 10.82 s)
barkley-sound  640x360   spp 1   native,  1 threads      0.8 s
barkley-sound  640x360   spp 1   native, 16 threads      0.2 s
barkley-sound  640x360   spp 1   wasm, 1 workers        1.04 s   (setup 0.11 s, slowest band 0.9 s)
barkley-sound  640x360   spp 1   wasm, 4 workers        0.75 s   (setup 0.38 s, slowest band 0.34 s)
barkley-sound  640x360   spp 1   wasm, 8 workers        1.02 s   (setup 0.81 s, slowest band 0.18 s)
barkley-sound  1280x720  spp 4   native,  1 threads     10.9 s
barkley-sound  1280x720  spp 4   native, 16 threads      1.1 s
barkley-sound  1280x720  spp 4   wasm, 1 workers       13.24 s   (setup 0.11 s, slowest band 13.1 s)
barkley-sound  1280x720  spp 4   wasm, 4 workers        5.35 s   (setup 0.39 s, slowest band 4.92 s)
barkley-sound  1280x720  spp 4   wasm, 8 workers        3.52 s   (setup 0.8 s, slowest band 2.76 s)
barkley-sound  1600x900  spp 16  native,  1 threads     65.2 s
barkley-sound  1600x900  spp 16  native, 16 threads      6.2 s
barkley-sound  1600x900  spp 16  wasm, 4 workers       29.69 s   (setup 0.37 s, slowest band 29.32 s)
barkley-sound  1600x900  spp 16  wasm, 8 workers       17.39 s   (setup 0.8 s, slowest band 16.55 s)
```

In Chrome, day-1320 took 0.68 s for a 640×360 1-sample preview, then 3.49 s for
1280×720 at 4 samples with 4 workers.

### Reading the numbers

- **Core speed.** One WASM worker is about 1.1–1.2× the time of one native thread, so the
  rendering core itself runs close to native speed in the browser.
- **Scaling.** Workers scale worse than linearly: 4 workers ≈ 2.7×, 8 ≈ 3.9×. There are two
  causes, and both are fixable in Step 2b:
  - **Uneven bands.** Rows full of terrain cost much more than rows of sky, so the slowest
    band sets the time. Handing out many small bands from a queue (say 32 for N workers)
    should get close to linear.
  - **Setup on every render.** Each render rebuilds the terrain's max-height pyramid in every
    worker: 0.1 s alone, up to 0.8 s with 8 starting together. If each worker keeps its
    `Render` and only updates the sun and camera, moving the sun slider skips setup entirely.
- **Data size.** A 2048² float32 window is 16.8 MB raw for each worker. That's fine on a
  desktop. On phones, use 2 workers or a 1024² window.

## Decisions for Jamie at GA

1. **Go or no-go at interactive speed.** On this machine:
   - a 1-sample preview is under 1 s
   - a good-looking 1280×720 at 4 samples takes about 2.5–3.5 s
   - full quality (1600×900, 16 samples) takes 12–17 s
   
   Recommendation: go.
2. **Defaults.** Recommended:
   - a 640×360, 1-sample preview on every change
   - then 1280×720 at 4 samples once the controls are still
   - 1600×900 at 16 samples only behind an explicit "render full quality" action
   
   The Step 2b optimizations above should bring the 4-sample refine down to about 1.5 s
   here. Recheck on a laptop and a phone at G2.

## Trying the test page

From the worktree root: `python3 -m http.server 8010 --bind 127.0.0.1`, then open
`http://localhost:8010/dev/wasm-test/` in Chrome on sol. From another machine, use an SSH
tunnel (sol's firewall blocks dev ports). Change the preset, size, samples, workers or
stage, or drag the time slider and let go to re-render.

To make more windows: `tools/make-window.py scenes/littleearth/NAME.toml dev/wasm-test/data
--cells 2048 --cell 20 --ahead 6000`, then copy the scene's TOML without its `dem` and
`path` lines (see the two in `data/`).

# Step 2b: persistent terrain and a band queue (2026-12-10)

Branch `wasm-loop` (worktree `~/t2i-loop`). Measured on sol (Ryzen 7 5700G: 8 cores, 16
threads), in Node 26 and headless Chrome 158. Other sessions share sol, so a run can be a
few percent slow; the load average is logged in `dev/ga/identity.txt`.

## What changed

- `src/lib.rs`: `Job::update(scene, land, sea)` sets a new scene up over the same DEM and
  keeps the terrain and its max-height pyramid; only a new `exaggeration` rebuilds it (from
  the same elevations, freeing the old pyramid first, since a WebAssembly instance's memory
  never shrinks). If the scene can't be drawn, the job is left as it was. `Job::new` and
  `Job::update` share one `place` step, so the CLI and the browser still set a render up in
  one place.
  - **Why reuse is exact.** `View::new` mutates exactly one thing in the terrain, its Earth
    curve (`set_curvature`: the tangent point and `zbottom`), and sets it from nothing but
    the scene and the DEM. A terrain placed for one scene and then another is in exactly the
    state a fresh one would be.
  - **`nodata_fill` is a third input to the terrain.** The DEM's nodata cells are filled when
    it is made. `Holes` remembers which cells they were (the browser build makes the DEM
    with a NaN fill, which marks exactly those cells), and `Job::refill` fills them again,
    so a scene that changes `nodata_fill` doesn't need the elevations sent again.
  - New unit tests: `update` after changes of sun, camera and exaggeration draws what a new
    `Job` draws; a failed `update` changes nothing; `Holes` fills as `Dem::from_grid` does;
    `refill` draws what a new `Job` draws. A deliberately stale Earth curve makes the first
    test fail, so it can see the thing it guards.
- `src/wasm.rs`: `Render` keeps its `Job`. New `render.setScene(scene, land, sea, width,
  height, spp)`, same arguments as the constructor minus the DEM, returns whether the
  terrain was rebuilt. A new DEM is a new `Render`.
- `web/js/pool.js` and `web/js/worker.js`: a page-agnostic pool with no UI.
  - `createPool({ bindings, wasm?, workers?, bandsPerWorker = 16, inflight = 1, spawn? })`
    compiles the module once and shares it with every worker.
  - `pool.setDem({ cols, rows, cell, east, north, epsg, nodata, elevations })`: the DEM goes
    to each worker with its next band.
  - `pool.render({ scene, land, sea, width, height, spp, stage, onBand })` cuts the picture
    into `workers × 16` bands, hands them out from a queue as workers come free, and calls
    `onBand({ id, y0, y1, width, rgba, ms })` as each arrives. It resolves with `{ id,
    cancelled, ms, setupMs, workMs, rebuilt, … }`.
  - A new `render` (or `setDem`, or `cancel()`) supersedes the one in progress: its queue is
    dropped, its promise resolves `cancelled: true`, and its late bands are thrown away.
  - A Rust panic in a worker replaces that worker.
  - Preview then refine is two `render` calls, the second after the first resolves.
- `dev/wasm-test/`: the bare page now draws through the pool, band by band, with the refine
  pass drawn over the preview scaled up. Its own `worker.js` is gone.
- `dev/ga/`: `cmp.mjs` drives `pool.js` and `worker.js` in Node (through `node-worker.mjs`)
  with the same `--target web` package the browser loads; `pkg-node/` is no longer needed.
  New modes `reuse`, `cancel` and `progressive`. `bench.sh` adds native 8 threads and cold
  and warm WASM times.

## Fidelity

- **CLI vs pooled WASM**: 22 of 22 identical, 0 pixels different. Both windows at
  640×360 spp 1, 1280×720 spp 4 and 1600×900 spp 16, each with 4 and with 8 workers, plus
  every stage (colour, sun, shadows, sky, water) at 480×270 spp 2 with 3 workers. Every
  render is cut into 16 bands per worker. From `dev/ga/identity.txt`:

  ```
  day-1320 1280x720 spp4 (8 workers): IDENTICAL: 0 of 921600 pixels differ, max 0
  day-1320 1600x900 spp16 (8 workers): IDENTICAL: 0 of 1440000 pixels differ, max 0
  barkley-sound 1280x720 spp4 (8 workers): IDENTICAL: 0 of 921600 pixels differ, max 0
  barkley-sound 1600x900 spp16 (8 workers): IDENTICAL: 0 of 1440000 pixels differ, max 0
  barkley-sound stage=water: IDENTICAL: 0 of 129600 pixels differ, max 0
  ```

  The warm render (terrain kept) was byte-identical to the cold one in all 16 WASM timing
  runs.
- **A kept pool vs a fresh one** (`cmp.mjs reuse`): 18 of 18 steps pass. One pool goes
  through these changes in turn:
  - the time of day
  - time and camera (heading, pitch, distance)
  - a smaller preview size
  - exaggeration 2.5
  - a south-west view
  - `nodata_fill = 500`
  - back to the scene as given
  - time and camera again

  At each step its picture matches a fresh pool's byte for byte, and the CLI's for the same
  scene pixel for pixel. In barkley-sound the fill changes 506 pixels, so the refill path is
  really tested. day-1320 has no nodata cells.

  ```
  barkley-sound reuse step 2 (time+camera, 480x270 spp2, terrain kept): SAME as a fresh pool; vs CLI IDENTICAL: 0 of 129600 pixels differ, max 0
  barkley-sound reuse step 6 (towards the nodata, nodata_fill 500, 480x270 spp2, terrain rebuilt): SAME as a fresh pool; vs CLI IDENTICAL: 0 of 129600 pixels differ, max 0
  barkley-sound reuse: nodata_fill 500 changes 506 pixels of the CLI's picture
  ```
- **Superseding** (`cmp.mjs cancel`): PASS for both windows.
  - A 1280×720 render superseded after 0.3 s resolves `cancelled: true` and delivers no
    bands afterwards.
  - The render that superseded it matches a fresh pool. It arrives 0.32 s (day-1320) and
    0.54 s (barkley-sound) after it was asked for, including the wait for bands already
    running.
  - A camera target outside the DEM rejects, and the next render is right.
  - `setDem` part-way cancels the render and builds the terrain again.
- **All 23 scenes**: `render-all.sh` gives 23 of 23 md5s identical to `baseline-md5.txt`.
- **In Chrome** (headless Chrome 158, driven over the DevTools protocol, on its own
  profile):
  - `/dev/wasm-test/` drew day-1320 with its defaults: 8 workers, a preview, then 1280×720
    at 4 samples. The canvas has FNV-1a 881524693 and byte sum 596682118, the same as the
    CLI's PNG (and as the earlier GA check).
  - Moving the time slider to 17:05 kept the terrain. The canvas (1667770887 / 512964364)
    matches the CLI's render of the same scene at 17:05.
  - No errors on the page.

## Speed

"cold" is the first render after `setDem`: it includes sending each worker the DEM and
building its terrain. "warm" is the next render, which keeps the terrain. "start" is
`createPool`: starting the workers and instantiating the shared module. "busy" is the summed
band time over workers × wall, i.e. how well the queue keeps the workers fed. Native times are
as the program reports them, including reading the window (about 0.2 s).

```
day-1320       640x360   spp 1   native,  1 threads     0.7 s
day-1320       640x360   spp 1   native,  8 threads     0.2 s
day-1320       640x360   spp 1   native, 16 threads     0.2 s
day-1320       640x360   spp 1   wasm,   1 workers  cold  0.89 s  warm  0.72 s   (start 0.04 s, cold setup 0.14 s, 16 bands, busy 99%)
day-1320       640x360   spp 1   wasm,   4 workers  cold  0.38 s  warm  0.19 s   (start 0.05 s, cold setup 0.19 s, 60 bands, busy 97%)
day-1320       640x360   spp 1   wasm,   8 workers  cold  0.37 s  warm   0.1 s   (start 0.06 s, cold setup 0.27 s, 120 bands, busy 100%)
day-1320       1280x720  spp 4   native,  1 threads     9.7 s
day-1320       1280x720  spp 4   native,  8 threads     1.4 s
day-1320       1280x720  spp 4   native, 16 threads     1.0 s
day-1320       1280x720  spp 4   wasm,   1 workers  cold 10.61 s  warm 10.48 s   (start 0.04 s, cold setup 0.13 s, 16 bands, busy 100%)
day-1320       1280x720  spp 4   wasm,   4 workers  cold  2.86 s  warm  2.71 s   (start 0.04 s, cold setup 0.18 s, 60 bands, busy 100%)
day-1320       1280x720  spp 4   wasm,   8 workers  cold  1.63 s  warm  1.41 s   (start 0.06 s, cold setup 0.21 s, 120 bands, busy 100%)
day-1320       1600x900  spp 16  native,  1 threads    58.3 s
day-1320       1600x900  spp 16  native,  8 threads     7.9 s
day-1320       1600x900  spp 16  native, 16 threads     5.5 s
day-1320       1600x900  spp 16  wasm,   4 workers  cold 16.16 s  warm 15.92 s   (start 0.05 s, cold setup 0.17 s, 60 bands, busy 100%)
day-1320       1600x900  spp 16  wasm,   8 workers  cold  8.59 s  warm  8.41 s   (start 0.06 s, cold setup 0.22 s, 113 bands, busy 98%)
barkley-sound  640x360   spp 1   native,  1 threads     0.8 s
barkley-sound  640x360   spp 1   native,  8 threads     0.2 s
barkley-sound  640x360   spp 1   native, 16 threads     0.2 s
barkley-sound  640x360   spp 1   wasm,   1 workers  cold  1.06 s  warm  0.91 s   (start 0.04 s, cold setup 0.13 s, 16 bands, busy 99%)
barkley-sound  640x360   spp 1   wasm,   4 workers  cold  0.42 s  warm  0.24 s   (start 0.04 s, cold setup 0.2 s, 60 bands, busy 97%)
barkley-sound  640x360   spp 1   wasm,   8 workers  cold  0.33 s  warm  0.12 s   (start 0.05 s, cold setup 0.23 s, 120 bands, busy 102%)
barkley-sound  1280x720  spp 4   native,  1 threads    11.1 s
barkley-sound  1280x720  spp 4   native,  8 threads     1.6 s
barkley-sound  1280x720  spp 4   native, 16 threads     1.2 s
barkley-sound  1280x720  spp 4   wasm,   1 workers  cold  13.4 s  warm 13.25 s   (start 0.04 s, cold setup 0.13 s, 16 bands, busy 100%)
barkley-sound  1280x720  spp 4   wasm,   4 workers  cold  3.58 s  warm  3.44 s   (start 0.05 s, cold setup 0.2 s, 60 bands, busy 100%)
barkley-sound  1280x720  spp 4   wasm,   8 workers  cold  2.06 s  warm  1.75 s   (start 0.06 s, cold setup 0.22 s, 120 bands, busy 100%)
barkley-sound  1600x900  spp 16  native,  1 threads    66.5 s
barkley-sound  1600x900  spp 16  native,  8 threads     9.0 s
barkley-sound  1600x900  spp 16  native, 16 threads     6.3 s
barkley-sound  1600x900  spp 16  wasm,   4 workers  cold 20.17 s  warm 20.13 s   (start 0.04 s, cold setup 0.19 s, 60 bands, busy 100%)
barkley-sound  1600x900  spp 16  wasm,   8 workers  cold 10.57 s  warm 10.49 s   (start 0.05 s, cold setup 0.2 s, 113 bands, busy 98%)
```

Against the first measurements (same machine, 8 workers, wall including starting workers):

```
                         before    now: cold    now: warm
day-1320       640x360    0.97 s      0.43 s      0.10 s
day-1320       1280x720   2.63 s      1.69 s      1.41 s
barkley-sound  1280x720   3.52 s      2.12 s      1.75 s
day-1320       1600x900  11.63 s      8.65 s      8.41 s
barkley-sound  1600x900  17.39 s     10.62 s     10.49 s
```

Preview then refine on a warm pool with 8 workers (`progressive.jsonl`): a 640×360, 1-sample
preview takes 0.11–0.12 s. The 1280×720, 4-sample refine that follows takes 1.47–1.53 s for
day-1320 and 1.53–1.64 s for barkley-sound, at 10:00, 15:30 and 19:00. The first preview
after `setDem` takes 0.25 s and 0.37 s. In Chrome the same pair took 0.12 s and 1.55 s.

### Reading the numbers

- **Persistent terrain** removes setup from every render after the first. A cold setup now
  costs 0.13–0.27 s, against 0.8 s before with 8 workers, because the module is compiled
  once and shared rather than compiled (and tiered up) in every worker.
- **The queue** keeps the workers 97–100 % busy, against 60–70 % with one band each.
  Band counts from 4 to 32 per worker, and 1 or 2 bands in flight, were all within a few
  percent of each other. 16 per worker and 1 in flight was the fastest by a hair, and
  smaller bands let a superseded render stop sooner.
- **The target.** 1280×720 at 4 samples with 8 workers:
  - day-1320 takes 1.41 s warm, so it meets the ~1.5 s goal.
  - barkley-sound takes 1.75 s with its 20:00 sun, and 1.53–1.64 s at other times of day.
  - With the workers kept busy, wall time is summed band time ÷ 8. That is the speed of the
    8 cores. WASM with 8 workers is now about 1.1–1.25× native with 8 threads (1.4 s and
    1.6 s, including about 0.2 s of reading the window), the same ratio as one worker to
    one thread.
- **Where the rest goes.** Ray–terrain intersection, layer by layer: summed band time on a
  warm pool, 1280×720 at 4 samples, 8 workers, rendering up to each stage.

  ```
                 colour   +sun   +shadows   +sky    +water   +haze
  day-1320        4.5 s   4.6 s    6.3 s   11.8 s   12.0 s   12.0 s
  barkley-sound   4.5 s   4.6 s    9.3 s   15.7 s   13.9 s   14.0 s
  ```

  - Camera rays are a third of it.
  - The sun's shadow rays are another third in barkley-sound, whose low evening sun makes
    them long.
  - The two sky-view rays per sample are the largest part.
  - Water is cheaper than the drained sea floor it covers.
  - Nothing outside the renderer's own arithmetic is left to cut.
- **Tried, no gain** (pixels identical, times within noise): `+simd128`; `wasm-opt -O4`;
  2 bands in flight per worker.
- **More workers.** sol has 16 hardware threads. Warm 1280×720 at 4 samples takes 1.24 s
  (day-1320) and 1.55 s (barkley-sound) with 12 workers, and 1.06 s and 1.35 s with 16, from
  one run each. The pool's default stays at `min(8, navigator.hardwareConcurrency)`, since
  each worker holds about 40 MB (the 2048² window plus its pyramid).
