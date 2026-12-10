# Copernicus DEM source: checks behind `src/cop.rs`, `src/resample.rs`, `src/wasm_source.rs`

The browser build reads elevation from the Copernicus DEM tiles on AWS (GLO-90 first).
These scripts check that reader against GDAL, offline, from tiles kept in the gitignored
`dev/cop-cache/`. Re-run them after any change to those files or to `src/geo.rs`.

## Scripts

- `cut.sh PRODUCT LON LAT HEADING AHEAD CELLS CELL OUT [SEA]` cuts a UTM window with the
  native `cop_window` example, downloading any tile it needs first. Writes `OUT.f32` and
  `OUT.json`, and prints the level, tile count, megabytes a browser would fetch, and timings.
- `cargo run --release --example cop_window -- level PRODUCT FACTOR TILE.tif OUT.f32` decodes
  one whole level of a tile.
- `warp-check.py OUT FACTOR` compares a window (cut with no SEA) with `gdalwarp -r bilinear`.
- `wasm-check.mjs PRODUCT LON LAT HEADING AHEAD CELLS CELL OUT [SEA]` builds the same window
  through the WASM `Source`, slicing byte ranges as the page will, and compares it with `OUT.f32`.
  Needs `dev/ga/pkg-node` (`wasm-pack build --target nodejs --out-dir dev/ga/pkg-node
  --no-default-features --features wasm`).
- `fetch-check.mjs BASE MASK.bin LON LAT HEADING AHEAD CELLS CELL OUT [SEA]` runs the page's own
  fetch code (`web/js/source.js`) in Node against `tools/dev-serve.py` and compares with `OUT.f32`.
- `to-tif.py OUT` makes `OUT.tif` from a window, so the command line can render it.

## Results (2026-12-10, sol, GDAL 3.13)

### Decoding: bit-identical to GDAL

Each level of three GLO-90 tiles, decoded by `cop_window level` and by `gdal_translate -of ENVI`
(`-oo OVERVIEW_LEVEL=0|1` for the overviews), compared with `cmp`: all nine identical.

```
tile             level 1 (full)   level 2          level 4
N49_00_W124_00   identical        identical        identical     1200 wide
N50_00_W125_00   identical        identical        identical      800 wide
S34_00_W071_00   identical        identical        identical     1200 wide
```

GLO-30 tile N49_00_W124_00 (blocks of 1024, up to 16 a level): levels 1, 2, 4 and 8 are
identical too. No GLO-30 window has been cut or compared yet.

### `unproject`: under a millimetre from PROJ

`cargo test geo` checks eleven points against `gdaltransform` in zones 10N (WGS 84 and NAD83)
and 19S, from the equator to 80°N and up to 700 km outside the zone on each side.

### Windows: within 2 mm of `gdalwarp`

`gdalwarp -r bilinear -et 0 -ovr NONE -wo XSCALE=1 -wo YSCALE=1` onto the window's grid:

```
window                              level   max |diff|    mean |diff|
-125.6 49.4    1024 cells of 90 m    1      0.001465 m    0.000141 m
-123.5 47.6     512 cells of 180 m   2      0.000854 m    0.000102 m
-123.5 47.6     512 cells of 360 m   4      0.000610 m    0.000034 m
-70.3 -33.4    1024 cells of 90 m    1      0.001465 m    0.000082 m   (southern zone, to 6110 m)
```

`XSCALE=1`/`YSCALE=1` matter: without them gdalwarp widens its kernel where the window is
coarser than the source (east-west, at these latitudes), which `resample.rs` doesn't do.
The comparison only works inside one width band, because a GDAL mosaic resamples tiles of
different widths; continuity across 50°N is covered by a unit test in `cop.rs` instead.

### WASM against native

Same windows through `wasm-check.mjs`: identical, or 3 cells in a million different by at most
0.00006 m (the two builds use different sin/cos/sinh code, which now and then tips an elevation
to the next float32).

### Through the dev proxy

`fetch-check.mjs` against `tools/dev-serve.py` (real range requests to the public buckets, from
sol): the windows match native to 0.00006 m.

```
view                         window               requests   MB      cold     again (headers kept)
Vancouver Island, 222        1024 cells of 180 m  14          4.7    3.7 s    2.4 s
Valais, 180                  1024 cells of 90 m    8         15.5    3.2 s    2.3 s
```

Node keeps no HTTP cache, so "again" still downloads every block; a browser won't.

### What a view costs

Megabytes are the tile headers plus the blocks at the level used. Each GLO-90 level of a tile
is a single block, so a tile is all or nothing: about 2.6–3.8 MB at level 1, 0.75–1.05 MB at
level 2, 0.21–0.29 MB at level 4. Times are native, one thread.

```
view                                window                 tiles   MB      decode   resample
Vancouver Island, heading 222       2048 cells of 90 m      7      16.7    116 ms   672 ms
                                    2048 cells of 180 m    19      13.6    159 ms   665 ms
                                    2048 cells of 360 m    55      12.3    367 ms   665 ms
                                    1024 cells of 90 m      4       9.5     78 ms   166 ms
                                    1024 cells of 180 m     7       4.7     68 ms   168 ms
                                    1024 cells of 360 m    18       3.5    101 ms   162 ms
Valais, heading 180                 2048 cells of 90 m      6      22.9    168 ms   724 ms
                                    1024 cells of 180 m     6       6.3     69 ms   166 ms
```

In Node, the WASM build takes about twice as long as native for both steps.

## Grid facts (from real tiles)

- Tile widths at GLO-90: 1200 below 50°, 800 from 50°, 600 from 60°, 400 from 70°, 240 from
  80° (seen in N49, N50, N60, N70, N80, S50 = 1200 and S51 = 800). GLO-30 is three times each.
  85–90° is taken to be a tenth of the full width and has not been seen.
- Headers are under 2 KB. The level-4 block starts at byte 926, so one request for the first
  300 KB or so would bring the header and level 4 together. Not done yet.
- Sea reads exactly 0.0. The renderer draws water where the ground is below the water level,
  and ground at exactly 0 isn't, so sea cells have to be pushed down. With a SEA value, a cell
  becomes sea only when all four samples around it are 0.0 (or their tile doesn't exist).
  Sea cells next to land go as far down as that land is high (1 m to SEA), the rest go to SEA.
  Mirroring the land puts the waterline about half-way between the last land cell and the
  first sea cell instead of hard against the land cells, which is what took the steps out of
  the shoreline (2026-12-10). With a murky `[water] clarity` the sea is one colour, apart from
  a pale fringe under a cell wide. So:
  - lakes stay flat land at their own height
  - land at exactly 0 m turns to sea
  - land below sea level stays land

## GC: the bare test page on Copernicus (2026-12-10, sol, headless Chrome, 8 workers)

`browser-check.mjs` drove `/dev/wasm-test/` through `tools/dev-serve.py` for six test places,
1024-cell windows, sea at −500 m. "Place" is fetching, decoding and resampling a new window
(cold browser cache, tiles from eu-central-1 through the local proxy). The renders are a
640×360 1-sample preview, then 1280×720 at 4 samples; moving the sun afterwards keeps the
terrain and takes the same again.

```
place                      window    level   tiles   requests   MB     place    preview   refine
Strathcona                 180 m     2       10      20          6.1   4.0 s    0.12 s    1.09 s
Vancouver Island, wide     360 m     4       16      22          3.0   3.9 s    0.15 s    1.62 s
Mount Rainier               90 m     1        4       8         15.5   3.8 s    0.14 s    1.40 s
Valais                     180 m     2        9      18          9.3   4.2 s    0.13 s    1.19 s
Lofoten (68°N)             180 m     2       10      20          1.8   3.4 s    0.12 s    1.20 s
Aconcagua (33°S)           180 m     2        9      18          8.3   4.3 s    0.13 s    1.27 s
```

No page errors. Seen in the pictures:

- Coasts are stepped where a 180 m or 360 m window fills the frame.
- The built-in land colours top out near 2000 m, so the Alps and the Andes come out almost
  all white.
- Lakes are flat patches of land colour.
