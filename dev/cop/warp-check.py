#!/usr/bin/env python3
"""Compare a window cut by cop_window with gdalwarp's bilinear warp of the same tiles.

    dev/cop/warp-check.py OUT FACTOR [10]

OUT.f32 / OUT.json are from dev/cop/cut.sh with no SEA value (so sea stays 0).
FACTOR is the level it used (1, 2, 4 or 8). Add 10 for GLO-30 tiles. The tiles are mosaicked at that level and
warped onto the window's grid with the exact transformer (-et 0) and no kernel
widening (XSCALE/YSCALE=1), which is plain point-sampled bilinear, as resample.rs does.
Prints the largest and mean absolute difference in metres.

Only meaningful where all the tiles have the same width (not across 50°, 60°, …),
since a GDAL mosaic resamples the narrower ones.
"""
import json, math, re, sys, tempfile
from pathlib import Path
import numpy as np
from osgeo import gdal, osr

gdal.UseExceptions()
out, factor = sys.argv[1], int(sys.argv[2])
cache = Path(__file__).parent / "../cop-cache"
# 30 for GLO-90 tiles (the default), 10 for GLO-30.
arcsec = sys.argv[3] if len(sys.argv) > 3 else "30"
g = json.load(open(out + ".json"))
ours = np.fromfile(out + ".f32", "<f4").reshape(g["rows"], g["cols"])
c, n = g["cell"], g["cols"]
te = [g["east"] - c / 2, g["north"] + c / 2 - n * c, g["east"] - c / 2 + n * c, g["north"] + c / 2]

# The window's corners in lon/lat, to pick the tiles that touch it.
utm, ll = osr.SpatialReference(), osr.SpatialReference()
utm.ImportFromEPSG(g["epsg"])
ll.ImportFromEPSG(4326)
for s in (utm, ll):
    s.SetAxisMappingStrategy(osr.OAMS_TRADITIONAL_GIS_ORDER)
pts = osr.CoordinateTransformation(utm, ll).TransformPoints(
    [(x, y) for x in np.linspace(te[0], te[2], 9) for y in np.linspace(te[1], te[3], 9)]
)
lons, lats = [p[0] for p in pts], [p[1] for p in pts]


def touches(name):
    ns, lat, ew, lon = re.search(r"_([NS])(\d+)_00_([EW])(\d+)_00_DEM", name).groups()
    lat, lon = int(lat) * (1 if ns == "N" else -1), int(lon) * (1 if ew == "E" else -1)
    pad = 0.01
    return (lon - pad < max(lons) and lon + 1 + pad > min(lons)
            and lat - pad < max(lats) and lat + 1 + pad > min(lats))


with tempfile.TemporaryDirectory() as tmp:
    srcs = []
    for t in sorted(cache.glob(f"Copernicus_DSM_COG_{arcsec}_*.tif")):
        if not touches(t.name):
            continue
        if factor == 1:
            srcs.append(str(t))
        else:
            ds = gdal.OpenEx(str(t), open_options=[f"OVERVIEW_LEVEL={int(math.log2(factor)) - 1}"])
            p = f"{tmp}/{t.stem}.vrt"
            gdal.Translate(p, ds, format="VRT")
            srcs.append(p)
    widths = {gdal.Open(p).RasterXSize for p in srcs}
    if len(widths) > 1:
        sys.exit(f"{out}: the tiles have different widths {sorted(widths)}; pick a window inside one band")
    vrt = gdal.BuildVRT("", srcs)
    w = gdal.Warp(
        "", vrt, format="MEM", dstSRS=f"EPSG:{g['epsg']}", outputBounds=te, xRes=c, yRes=c,
        resampleAlg="bilinear", errorThreshold=0, overviewLevel="NONE",
        warpOptions=["XSCALE=1", "YSCALE=1"], outputType=gdal.GDT_Float32,
    )
    theirs = w.ReadAsArray()

d = np.abs(ours.astype("f8") - theirs)
print(f"{Path(out).name}: {n} x {n} cells of {c:g} m, level {factor}: "
      f"max |diff| {d.max():.6f} m, mean {d.mean():.7f} m, "
      f"cells over 1 cm: {(d > 0.01).sum()}, elevations {ours.min():.0f} to {ours.max():.0f} m")
if d.max() > 0.01:
    r, col = np.unravel_index(d.argmax(), d.shape)
    print(f"  worst at row {r}, col {col}: ours {ours[r, col]}, gdalwarp {theirs[r, col]}")
