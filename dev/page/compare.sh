#!/usr/bin/env bash
# The G2 pixel check: for each N.zip and N.png that check.mjs saved in OUT_DIR, draw the
# zip's scene with the command line and compare it with the page's canvas, pixel for pixel.
#   dev/page/compare.sh OUT_DIR
set -euo pipefail
out=$(realpath "$1")
bin=$(realpath "$(dirname "$0")/../../target/release/terrain2image")
for z in "$out"/*.zip; do
  n=$(basename "$z" .zip)
  d="$out/$n-cli"
  mkdir -p "$d"
  (cd "$d" && unzip -qo "$z" && "$bin" scene.toml $(sed -n 's/^# Draw it again with: terrain2image scene.toml//p' scene.toml) >/dev/null 2>&1)
  python3 - "$out/$n.png" "$d/picture.png" <<'PY'
import sys
import numpy as np
from osgeo import gdal
gdal.UseExceptions()
a, b = (gdal.Open(p).ReadAsArray()[:3].astype(int) for p in sys.argv[1:3])
if a.shape != b.shape:
    sys.exit(f"{sys.argv[1]}: sizes differ, page {a.shape} and command line {b.shape}")
d = np.abs(a - b).max(axis=0)
print(f"{sys.argv[1].split('/')[-1]}: {'IDENTICAL' if d.max() == 0 else 'DIFFERENT'}: "
      f"{(d > 0).sum()} of {d.size} pixels differ, max {d.max()}")
sys.exit(0 if d.max() == 0 else 1)
PY
done
