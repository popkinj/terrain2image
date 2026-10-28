#!/usr/bin/env python3
"""Check terrain2image's lighting against GDAL: render a DEM straight down, white, lit by the
sun alone (no shadows, sky, water or haze), and compare it pixel for pixel with
`gdaldem hillshade -alg ZevenbergenThorne`, which uses the same slope estimate.

Usage:  python3 tools/check-ortho.py dem.tif [path/to/terrain2image]

Run it from the repository root, or pass the path to the binary; it defaults to
target/release/terrain2image. Exits non-zero if any cell is off by more than 1.
Needs the GDAL CLI tools, python osgeo bindings and numpy.
"""
import os, sys, subprocess, tempfile
import numpy as np
from osgeo import gdal
gdal.UseExceptions()

dem = os.path.abspath(sys.argv[1])
exe = os.path.abspath(sys.argv[2] if len(sys.argv) > 2 else "target/release/terrain2image")
AZ, ALT, Z = 315, 45, 1.5
tmp = tempfile.mkdtemp(prefix="t2i-check-")
w = gdal.Open(dem).RasterXSize

open(f"{tmp}/white.txt", "w").write("0 255 255 255\n")
open(f"{tmp}/scene.toml", "w").write(f"""
dem = "{dem}"
exaggeration = {Z}
earth_curvature = false
[camera]
ortho = true
[output]
path = "{tmp}/t2i.png"
width = {w}
spp = 1
tonemap = "clamp"
encoding = "linear"
bits = 16
[ramps]
land = "{tmp}/white.txt"
sea = "{tmp}/white.txt"
[sun]
azimuth = {AZ}
altitude = {ALT}
color = "#ffffff"
intensity = 1.0
""")
subprocess.run([exe, f"{tmp}/scene.toml", "--stage", "sun"], check=True)
subprocess.run(["gdaldem", "hillshade", "-q", "-alg", "ZevenbergenThorne", "-az", str(AZ), "-alt", str(ALT),
                "-z", str(Z), dem, f"{tmp}/gdal.tif"], check=True)

png, tif = gdal.Open(f"{tmp}/t2i.png"), gdal.Open(f"{tmp}/gdal.tif")
ours = png.GetRasterBand(1).ReadAsArray().astype(np.float64) / 65535.0
theirs = tif.ReadAsArray().astype(np.float64)
ours, theirs = ours[1:-1, 1:-1], theirs[1:-1, 1:-1]          # gdaldem leaves the edges as nodata
valid = theirs > 0
diff = np.abs((1 + 254 * ours) - theirs)[valid]
print(f"{valid.sum():,} cells compared: mean |diff| {diff.mean():.3f}, max {diff.max():.2f} "
      f"(gdaldem units, 1-255); {100 * (diff <= 1).mean():.3f}% within 1")
sys.exit(0 if diff.max() <= 1.0 else 1)
