# Page checks: the playground page against the command line

Re-run these after any change to `web/js/`, the renderer or the WASM build. They need
`google-chrome-stable`, Node, `unzip`, a release build of the CLI (`cargo build --release`)
and, for the comparison, GDAL's Python bindings and numpy.

- `check.mjs BASE OUT_DIR ['#link' …]` opens the page in a headless Chrome with a throwaway
  profile, once per link (default: the page's first view). With no link, or a link to the
  still's view, the page shows the still and draws nothing: the check fails if it fetched
  any elevation, or if with no link it drew, and then asks it to draw. A link to any other
  view the page draws by itself. The check waits for the picture and saves `OUT_DIR/N.png`
  (the canvas) and `N.zip` (the scene and elevation the page drew from). It prints how the
  page opened (`on the still` or `drawing by itself`), the status line and any page errors.
  - `WIDTH=390 HEIGHT=844` sets the window; `SHOT=1` also saves a screenshot as `N-page.png`;
    `SCHEME=light` or `dark` sets the page's colour scheme (the pictures are night in both).
- `compare.sh OUT_DIR` unzips each `N.zip`, draws its `scene.toml` with
  `target/release/terrain2image` and compares the result with `N.png` pixel for pixel. It
  prints IDENTICAL or DIFFERENT for each and fails on any difference.
- `archive.js` and `export.js` build that zip inside the page (a float32 GeoTIFF of the
  elevation window plus the scene). They are loaded only by `check.mjs`; the page itself has
  no download of this kind.

```sh
python3 tools/dev-serve.py 8010 &
node dev/page/check.mjs http://127.0.0.1:8010 /tmp/page-check '' '#place=fuji&stage=sun'
dev/page/compare.sh /tmp/page-check
```

`dev/` is not deployed, so `check.mjs` works against the dev server, not the live site.

## The still

The page opens on `START` in `web/js/scenes.js` (its place as `PLACES` has it, all stages)
and shows `web/img/default-night.webp` without drawing. After changing that place's camera
or sun, the look or the renderer, draw it again from the page's own canvas and write it as
WebP at quality 90 (about 140 KB):

```sh
node dev/page/check.mjs http://127.0.0.1:8010 /tmp/still
python3 -c 'from PIL import Image
Image.open("/tmp/still/0.png").convert("RGB").save("web/img/default-night.webp", quality=90, method=6)'
```

The check must say `(opened on the still)`.

The share card (`og:image` in `web/index.html`) is the same picture cropped to 1200×630.
Make it again whenever the still changes, under a new filename: Facebook, X and LinkedIn
cache a share image by its URL, so a new picture at the old URL keeps showing the old one.
Update `og:image` and `og:image:alt` to match, and `git rm` the old file.

```sh
magick web/img/default-night.webp -resize 1200x675 -gravity center -crop 1200x630+0+0 \
  +repage -strip -quality 88 web/img/og-<place>.jpg
```

## Results (2026-12-16, sol)

Every picture in the night look, with no colour control. Each IDENTICAL, 0 of 921,600 pixels
different: the Grand Canyon start view with no link, from its full link, and from an older
link with `look=paper` (no longer read), each opening on the still with no elevation
fetched; and `#place=fuji&stage=sun` and `#place=rainier`, each drawing by itself. The start
view drawn again is identical to the render `default-night.webp` was made from.

## Results (2026-12-11, sol)

Every view tried was IDENTICAL, 0 of 921,600 pixels different: the first view in both colour
grades, each built-in place, `#at=86.92,27.99`, `#at=44.3,39.7` (a place GLO-30 lacks, drawn
from GLO-90), a 460 km low view of Vancouver Island and a December `stage=shadows` view.
