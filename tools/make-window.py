#!/usr/bin/env python3
"""Cut a window of a scene's DEM for the browser build.

    tools/make-window.py SCENE.toml OUT_DIR [--cells 2048] [--cell 20] [--ahead 0]

Writes three files named after the scene, all holding the same elevations:

  NAME.tif   a GeoTIFF, so the command line can render the window
             (point a copy of the scene's `dem` at it)
  NAME.f32   the raw elevations, little-endian float32, row-major, row 0 north
  NAME.json  the grid: cols, rows, cell, east and north of the centre of cell (0, 0),
             epsg and nodata, which is what the browser's Render takes

The window is a square of --cells x --cells cells of --cell metres, resampled by
averaging, centred on the scene's camera target and moved --ahead metres further along
the camera's heading (so more of the ground beyond the target fits in).

Needs GDAL's Python bindings and numpy.
"""

import argparse
import json
import math
import sys
import tomllib
from pathlib import Path

import numpy as np
from osgeo import gdal, osr

gdal.UseExceptions()


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("scene", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("--cells", type=int, default=2048)
    ap.add_argument("--cell", type=float, default=20.0, help="metres")
    ap.add_argument("--ahead", type=float, default=0.0, help="metres along the heading")
    a = ap.parse_args()

    scene = tomllib.loads(a.scene.read_text())
    dem_path = (a.scene.parent / scene["dem"]).resolve()
    cam = scene.get("camera", {})
    target = cam.get("target")
    if not target or "lon" not in target:
        sys.exit(f"{a.scene}: needs a camera target as {{ lon, lat }}")

    src = gdal.Open(str(dem_path))
    srs = osr.SpatialReference(wkt=src.GetProjection())
    srs.AutoIdentifyEPSG()
    epsg = int(srs.GetAuthorityCode(None) or 0)

    wgs84 = osr.SpatialReference()
    wgs84.ImportFromEPSG(4326)
    wgs84.SetAxisMappingStrategy(osr.OAMS_TRADITIONAL_GIS_ORDER)
    srs.SetAxisMappingStrategy(osr.OAMS_TRADITIONAL_GIS_ORDER)
    x, y, _ = osr.CoordinateTransformation(wgs84, srs).TransformPoint(
        target["lon"], target["lat"]
    )
    heading = math.radians(cam.get("heading", 0.0))
    x += a.ahead * math.sin(heading)
    y += a.ahead * math.cos(heading)

    half = a.cells * a.cell / 2
    # Snap the window to the output grid so its edges fall on whole cells.
    ulx = math.floor((x - half) / a.cell) * a.cell
    uly = math.ceil((y + half) / a.cell) * a.cell
    win = [ulx, uly, ulx + a.cells * a.cell, uly - a.cells * a.cell]

    a.out.mkdir(parents=True, exist_ok=True)
    name = a.scene.stem
    tif = a.out / f"{name}.tif"
    nodata = src.GetRasterBand(1).GetNoDataValue()
    gdal.Translate(
        str(tif),
        src,
        projWin=win,
        xRes=a.cell,
        yRes=a.cell,
        resampleAlg="average",
        outputType=gdal.GDT_Float32,
        creationOptions=["COMPRESS=DEFLATE", "TILED=YES"],
    )

    # Read the GeoTIFF back, so the raw file holds exactly what the command line will read.
    ds = gdal.Open(str(tif))
    gt = ds.GetGeoTransform()
    z = ds.GetRasterBand(1).ReadAsArray().astype("<f4")
    z.tofile(a.out / f"{name}.f32")
    grid = {
        "cols": ds.RasterXSize,
        "rows": ds.RasterYSize,
        "cell": gt[1],
        "east": gt[0] + 0.5 * gt[1],
        "north": gt[3] + 0.5 * gt[5],
        "epsg": epsg,
        "nodata": nodata,
    }
    (a.out / f"{name}.json").write_text(json.dumps(grid, indent=1) + "\n")
    valid = z[np.isfinite(z) & (z != nodata if nodata is not None else True)]
    print(
        f"{name}: {grid['cols']} x {grid['rows']} cells of {a.cell:g} m, EPSG:{epsg}, "
        f"{valid.min():.0f} to {valid.max():.0f} m, {z.nbytes / 1e6:.1f} MB raw"
    )


if __name__ == "__main__":
    main()
