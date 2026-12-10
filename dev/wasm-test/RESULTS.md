# GA: speed and fidelity of the WebAssembly build (2026-12-10)

Branch `wasm-playground` (worktree `~/terrain2image-wasm`), uncommitted.
Measured on sol (16 cores). Nothing here has been tried on a laptop or a phone yet.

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
