#!/usr/bin/env python3
"""same.py CLI.png WASM.rgba W H — are the two pictures identical, pixel for pixel?"""
import sys

import numpy as np
from osgeo import gdal

gdal.UseExceptions()
png, rgba, w, h = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
ds = gdal.Open(png)
cli = np.stack([ds.GetRasterBand(b).ReadAsArray() for b in (1, 2, 3)], axis=-1)
wasm = np.fromfile(rgba, dtype=np.uint8).reshape(h, w, 4)[..., :3]
if cli.shape != wasm.shape:
    sys.exit(f"DIFFERENT SIZE {cli.shape} vs {wasm.shape}")
diff = np.abs(cli.astype(int) - wasm.astype(int))
n = int((diff.max(axis=-1) > 0).sum())
print(f"{'IDENTICAL' if n == 0 else 'DIFFERENT'}: {n} of {w * h} pixels differ, max {diff.max()}")
sys.exit(0 if n == 0 else 1)
