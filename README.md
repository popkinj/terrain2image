# terrain2image

Render an oblique, sun-lit, elevation-coloured view of a digital elevation model, sea floor and all, from one self-contained binary.

![Central Vancouver Island from high over the Strait of Georgia, looking south-west past Lasqueti and Texada islands to the Arrowsmith range](images/regional.jpg)

You give it a GeoTIFF DEM and a short scene file that says where the camera is and where the sun is. It traces a ray through every pixel into the terrain. Ground is coloured by elevation and lit by the sun, with cast shadows, and by the sky. Below sea level, the sea floor is seen *through* water that reflects the sky and absorbs red light faster than blue, so depth reads as colour: turquoise shelves and navy trenches.

It was written for [Little Earth](https://littleearth.ca/). The Field Note [Seeing Through the Salish Sea](https://littleearth.ca/blog/seeing-through-the-strait/) shows what it makes of Vancouver Island, with the command and scene file behind every picture.

To try it without installing anything, open the [playground](https://terrain2image.littleearth.ca/). It runs the same renderer in your browser, anywhere on Earth (see [In the browser](#in-the-browser)).

## Install

terrain2image is written in Rust and needs Rust 1.85 or later. If you don't have Rust, install it with [rustup](https://rustup.rs/). Then install it from [crates.io](https://crates.io/crates/terrain2image), which builds it and puts it in `~/.cargo/bin`, on your PATH:

```sh
cargo install terrain2image
```

Or build it from a clone:

```sh
git clone https://github.com/popkinj/terrain2image
cd terrain2image
cargo build --release        # → target/release/terrain2image
cargo install --path .       # optional: also put it in ~/.cargo/bin, on your PATH
```

- **Always build with `--release`.** A debug build works, but renders many times slower.
- **Nothing else to install.** TIFF and PNG are read and written in pure Rust, so there is no GDAL, PROJ, Python or other C library to install, and the result is a single executable.
- **Faster on your own machine.** `RUSTFLAGS="-C target-cpu=native" cargo build --release` builds for your CPU's full instruction set, which may render a little faster. That binary may not run on older CPUs.
- **Cores.** Rendering uses every CPU core. To use fewer, set `RAYON_NUM_THREADS`, e.g. `RAYON_NUM_THREADS=4 terrain2image scene.toml`.
- **No default toolchain?** If `cargo` says rustup has no default toolchain configured, run `rustup default stable` first.

## Use

```sh
terrain2image scene.toml                    # render as the scene describes
terrain2image scene.toml -o preview.png --width 800 --height 450 --spp 4    # quick preview
terrain2image scene.toml --stage shadows    # stop after a layer (see below)
terrain2image scene.toml --ortho            # straight down over the whole DEM
```

While it works, it prints the DEM's size and elevation range, where the camera ended up, the sun's direction (when worked out from a `time`) and how long the render took, to standard error.

### Command-line options

```
terrain2image [OPTIONS] <SCENE>
```

- `<SCENE>`: the scene file (TOML). Relative paths inside it are relative to the file, not to where you run the command.
- `-o, --out <PATH>`: write the PNG here instead of to the scene's `output.path`.
- `--width <PIXELS>`: override `output.width`.
- `--height <PIXELS>`: override `output.height`. The two are independent: `--width` alone keeps the scene's `height`, so for a smaller copy of a scene with a fixed height, give both. `--height 0` brings back the automatic height.
- `--spp <N>`: override `output.spp`, the samples per pixel. 1 to 4 is plenty for a preview.
- `--stage <STAGE>`: stop after one layer of the picture: `colour`, `sun`, `shadows`, `sky`, `water` or `haze` (the default: everything). See [Stages](#stages).
- `--ortho`: look straight down at the whole DEM with no perspective, as `camera.ortho = true` does.
- `-h, --help`: print the options.
- `-V, --version`: print the version.

Everything else is set in the scene file.

### The scene file

Every setting has a default, so a scene only needs a `dem` and a camera. Relative paths are relative to the scene file. Here is everything, with the defaults:

```toml
dem = "dem.tif"
exaggeration = 1.5          # multiplies elevations (and depths), not the Earth's curve
earth_curvature = true      # the ground and sea drop away with distance, as they really do
# nodata_fill = -500        # elevation for nodata cells; default: the lowest valid one

[camera]
target = { lon = -124.07, lat = 49.25 }   # or { x = ..., y = ... }; default: the DEM's centre
heading = 0                 # compass direction the camera faces, degrees
pitch = 25                  # degrees below the horizon
distance = 30000            # metres from the camera to the target
fov = 40                    # horizontal field of view, degrees
ortho = false               # look straight down at the whole DEM instead

[output]
path = "render.png"
width = 1600
height = 0                  # 0: two-thirds of the width (ortho: the DEM's aspect ratio)
spp = 16                    # samples per pixel: smoother edges, shadows and sky light
exposure = 1.0              # multiplies the light before tone mapping
tonemap = "filmic"          # or "clamp"
encoding = "srgb"           # or "linear"
bits = 8                    # 8 (dithered, so gradients don't band) or 16
seed = 1                    # for the random sampling and dithering; same seed, same image

[ramps]
# land = "ramps/land.txt"   # gdaldem color-relief format; defaults are built in
# sea = "ramps/sea.txt"
linear = false              # true: blend in straight lines exactly as gdaldem does

[sun]
azimuth = 135               # compass direction of the sun, degrees from the DEM's grid north
altitude = 30               # degrees above the horizon
# time = 2026-10-22T11:11:00-07:00   # or: the real sun at this moment (instead of azimuth/altitude)
# at = { lon = -124.12, lat = 49.20 } # the place it's worked out for; default: the camera target
color = "#fff4e0"
intensity = 2.0
size = 1.0                  # apparent diameter, degrees; larger gives softer shadows
shadows = true

[sky]
zenith = "#5f8fc4"
horizon = "#c9d8e6"
intensity = 0.5             # how strongly the sky lights the ground
rays = 2                    # per sample, to find how much sky each point sees
reach = 4000                # metres; ridges further away don't block the sky

[water]
enabled = true
level = 0                   # elevation of the surface, metres
clarity = [60, 180, 320]    # metres of water that dim red, green, blue to 37 %
color = "#0d3557"           # the colour deep water takes on
ior = 1.333                 # refractive index of the water
reflect_land = true
glint = 400                 # sharpness of the sun's glint; 0 for none
isobaths = 0                # a faint line on the sea floor every N metres of depth

[haze]
enabled = true
distance = 100000           # metres of sea-level air that fade a view to 37 %
height = 1500               # the haze thins by 1/e for every this many metres up
# color = "#c9d8e6"         # default: the sky's horizon colour
```

Unknown keys are an error, so a misspelt setting can't be silently ignored.

### Colour ramps

Ramps use GDAL's `gdaldem color-relief` text format, one `elevation red green blue` stop per line. Any file you use here also works with `gdaldem color-relief` for a flat preview. There are two ramps: `land` for ground at or above water level and `sea` for the sea floor. The defaults are [`ramps/land.txt`](ramps/land.txt) and [`ramps/sea.txt`](ramps/sea.txt). [`ramps/land-night.txt`](ramps/land-night.txt) and [`ramps/sea-night.txt`](ramps/sea-night.txt) are darker, greyer alternatives that sit well on a dark background; the pictures here use them.

By default, colours blend along a smooth curve between stops (monotone cubic, Fritsch–Carlson), not in straight lines. On a lit surface, the kinks of straight-line blending show up as false contours.

### Stages

`--stage` stops after one layer of the picture, which is handy for seeing what each one does:

| stage     | adds                                                  |
|-----------|-------------------------------------------------------|
| `colour`  | elevation colours, unlit; the sea is drained          |
| `sun`     | direct sunlight                                       |
| `shadows` | cast shadows                                          |
| `sky`     | light from the sky, less where ridges hide it         |
| `water`   | the sea                                               |
| `haze`    | haze, thicker low down (the default: everything)      |

![The six stages of one render, left to right and top to bottom: colour, sun, shadows, sky, water, haze](images/stages.jpg)

*The six stages, left to right and top to bottom: `colour`, `sun`, `shadows`, `sky`, `water`, `haze`.*

## The DEM

The DEM must be a single-band GeoTIFF in a **projected CRS in metres, north-up, with square cells**, which is what `gdalwarp` gives you:

```sh
gdalwarp -t_srs EPSG:32610 -tr 25 25 -r bilinear -co COMPRESS=DEFLATE -co PREDICTOR=3 in.tif dem.tif
```

- **Values** can be Float32 (best), Float64, Int16, UInt16, Int32 or Byte, in metres.
- **Nodata** is a cell equal to the GeoTIFF's nodata value, or not a number, or more than 100 km from 0. Nodata cells are filled with the lowest valid elevation, or with `nodata_fill` if you set one. To interpolate across holes instead, see below.
- **Camera targets** can be given as `{ lon, lat }` when the GeoTIFF carries one of these EPSG codes: UTM on WGS 84 (EPSG:326xx north, 327xx south), UTM on NAD83 (EPSG:269xx, zones 1–23) or BC Albers (EPSG:3005). For any other CRS, use `{ x, y }` in the DEM's own coordinates.
- **Memory.** The whole DEM is held in memory, at about 10 bytes a cell with the pyramid that speeds up ray tracing. A 10,000 × 10,000 DEM takes about 1 GB.

### Preparing a DEM

terrain2image reads the DEM as it is: it doesn't reproject, merge or interpolate. GDAL does that beforehand. These are the steps a land + sea DEM usually needs. The examples are for UTM zone 10N with 10 m cells; change the EPSG code, window and cell size to suit.

1. **Choose a window and a cell size.** Crop to what the camera will see, plus a margin: past the DEM's edge there is no ground, and the sky shows through. Cells finer than the source data add size, not detail.

2. **Put land and sea on one grid.** Warp both to the same CRS, extent (`-te`, in the target CRS) and cell size (`-tr`):

   ```sh
   gdalwarp -t_srs EPSG:32610 -te 400000 5440000 440000 5470000 -tr 10 10 \
     -r bilinear -dstnodata -9999 land-source.tif land.tif
   gdalwarp -t_srs EPSG:32610 -te 400000 5440000 440000 5470000 -tr 10 10 \
     -r cubicspline -dstnodata -9999 bathymetry-source.tif sea.tif
   ```

   Bathymetry is often much coarser than land data (100 m against 1–25 m, say). Upsampled bilinearly, its cells show on a lit sea floor as diamond-shaped facets; `-r cubicspline` smooths them away. Give `-te` in the target CRS rather than in lon/lat with `-te_srs`: how `-te_srs` turns a lon/lat box into a grid has changed between GDAL versions.

3. **Put both on the same vertical datum.** Land heights are usually above mean sea level (in Canada, CGVD2013). Nautical bathymetry is usually depth below *chart datum*, roughly the lowest tide, with tidal flats given as positive "drying heights". Left alone, the sea floor sits a few metres too high and drying flats come out as land. Lower the bathymetry by the height of mean sea level above chart datum at your site, which tide-station data gives (around the Strait of Georgia, BC, it is about 3 m):

   ```sh
   gdal_calc.py -A sea.tif --calc="A - 3" --NoDataValue=-9999 --outfile=sea-msl.tif
   ```

   One constant is an approximation, as the difference varies along a coast.

4. **Merge them so the coastline falls in the right place.** terrain2image draws the coast wherever the DEM crosses `water.level` (0 m by default): ground at or above it is land, and below it is sea floor seen through water. Land DEMs often store the sea as 0 or as nodata, so take the land where it is above 0 and the bathymetry everywhere else:

   ```sh
   gdal_calc.py -A land.tif -B sea-msl.tif --calc="numpy.where(A > 0, A, B)" \
     --hideNoData --NoDataValue=-9999 --co COMPRESS=DEFLATE --co PREDICTOR=3 --outfile=dem.tif
   ```

   `--hideNoData` lets a nodata land cell (-9999, which is not above 0) fall through to the bathymetry instead of making the result nodata. Keep land a little above 0 and the sea floor a little below it, so a cell's side of the coast is never in doubt.

5. **Fill what's left, if you like.** Holes left after the merge get terrain2image's flat fill (see above). To interpolate across them instead, use `gdal_fillnodata.py dem.tif dem-filled.tif`; `-md` sets how many cells it will reach across.

6. **Check it.** `gdalinfo dem.tif` should show one band, a projected CRS with an EPSG code, and a square pixel size. Then look at the whole thing from above, unlit and with the sea drained:

   ```sh
   terrain2image scene.toml --ortho --stage colour --width 800 --height 0 -o check.png
   ```

## How it works

- **Finding the ground.** Elevations sit at cell centres, and the surface between four of them is bilinear. A pyramid of maximum heights, each level half the size of the last, lets a ray step over any block it passes clear above. Only near the ground does it look at individual cells. Inside a cell the test is exact: along a straight line, a bilinear patch is a quadratic, and so is the Earth's curvature drop, so the hit is the first root of a quadratic.
- **Hillshading, in 3D.** The sun lights each point by the cosine of its angle to the surface (Lambert), and a shadow ray finds whether anything is in the way. A few rays cast at the sky find how much of it each point can see. There is no baked 2-D hillshade, so nothing is shaded twice. Looking straight down with shadows and sky off, the result matches `gdaldem hillshade -alg ZevenbergenThorne` to within its rounding (see [Checking it](#checking-it)).
- **The sun.** One direction lights every point and casts every shadow. Set it by hand, or give a `time` (a TOML date-time with its UTC offset) and it is worked out with the NOAA solar calculator's equations, good to about 0.01°, then raised by the atmosphere's refraction. A hand-set `azimuth`, like the camera's `heading`, is measured from the DEM's grid north, as `gdaldem` does. A worked-out sun is measured from true north and turned to the grid, which in UTM or BC Albers can be a degree or two off.
- **Water.** The sea surface follows the Earth's curve. It reflects the sky (and the land) more strongly at grazing angles, using Schlick's Fresnel approximation, and bends the rest of the light down to the floor. On the way down and back, each colour channel fades exponentially with distance travelled (Beer–Lambert). The water's own colour fills in what is lost. Sunlight on the floor is bent and dimmed the same way.
- **Haze** fades distant things towards the horizon colour. It thins exponentially with height, so valleys fade before ridges.

## Checking it

```sh
cargo test --release                       # ray hits vs brute force, projections vs PROJ, ramps
python3 tools/check-ortho.py dem.tif       # lighting vs gdaldem hillshade
```

`tools/check-ortho.py` renders a DEM straight down, white and lit by the sun alone, and compares it cell by cell with `gdaldem hillshade -alg ZevenbergenThorne`. It fails if any cell is off by more than 1 on gdaldem's 1–255 scale. Run it from the repository root after a release build, or pass the path to the binary as a second argument. It needs GDAL's command-line tools, its Python bindings and numpy.

## Example scenes

[`scenes/`](scenes/) holds the scenes behind the Vancouver Island renders, as worked examples of camera, sun and colour settings:

- `regional.toml`: central Vancouver Island from high over the Strait of Georgia, from a 25 m DEM (the picture at the top). The sun is worked out from a date and time, and the darker ramps, warm sun and dark sky give it a "night" look.
- `coast-to-coast.toml`: looking west across the whole island, from the Strait of Georgia to Barkley Sound, as a 4:1 strip under the low winter-solstice sun (below). Same DEM and look.
- `central-island.toml`: a closer view of the east coast at 10 m, with the default colours.
- [`littleearth/`](scenes/littleearth/): every render on [littleearth.ca](https://littleearth.ca/) and in its Field Note, from the site's night and sand-paper page headers to the west coast, the mountains, straight-down LiDAR views, a drained Barkley Sound and three in made-up colours. Their extra ramps are in [`ramps/`](ramps/): `land-day`, `land-paper` and `sea-paper` (the site's grades), `land-coast`, `land-winter`, `land-plaster` and `sea-dry`, and for the made-up colours `land-bands` and `sea-bands` (hard-edged bands, with `linear = true`), `land-riso` and `sea-riso`, and `land-multibeam` and `sea-multibeam`.

Their DEMs are not in the repository. They were made from the data below, along the lines of [Preparing a DEM](#preparing-a-dem).

![Looking west across Vancouver Island under a low winter sun, from the Strait of Georgia over the Arrowsmith range and Alberni Inlet to Barkley Sound](images/coast-to-coast.jpg)

## In the browser

The same renderer, built as WebAssembly, runs at [terrain2image.littleearth.ca](https://terrain2image.littleearth.ca/). You pick a place, the sun and the camera, and the page draws the view in your browser. A picture drawn there is pixel for pixel what the command line draws from the same scene and elevations.

- **Elevation.** The page reads the [Copernicus DEM](https://registry.opendata.aws/copernicus-dem/) (GLO-30 and GLO-90) with range requests and resamples a window around the view to a UTM grid. That data has no sea floor, so the sea is drawn as a flat colour.
- **Build it.** `wasm-pack build --target web --no-default-features --features wasm` writes the package to `pkg/`.
- **Run it locally.** `python3 tools/dev-serve.py` serves [`web/`](web/) and `pkg/` at `http://127.0.0.1:8010/` and passes elevation requests through to the Copernicus buckets.
- **Host it.** The page is static files. [`web/SETUP.md`](web/SETUP.md) describes the S3 and CloudFront setup, `tools/aws-setup.sh` does it step by step, and `deploy.sh` uploads.
- **Check it.** [`dev/page/`](dev/page/) compares the page's canvas with the command line. [`dev/cop/`](dev/cop/) checks the Copernicus reader against GDAL.

## Data

The Vancouver Island renders use the provincial DEM and LiDAR from [DataBC](https://www2.gov.bc.ca/gov/content/data/geographic-data-services/topographic-data/elevation) for land and [Non-Navigational (NONNA) bathymetry](https://open.canada.ca/data/en/dataset/d3881c4c-650d-4070-bf9b-1e00aabf0a1d) from the Canadian Hydrographic Service for the sea floor. NONNA is not for navigation, and neither are these pictures.

The renders contain information licensed under the Open Government Licence – British Columbia and the Open Government Licence – Canada.

The browser page uses the Copernicus DEM; its notice is in the page's footer.

## Licence

MIT. See [LICENSE](LICENSE).
