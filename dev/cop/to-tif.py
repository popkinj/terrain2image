#!/usr/bin/env python3
"""Turn a window (OUT.f32 + OUT.json from cut.sh) into OUT.tif, so the command line can render it."""
import json, sys
import numpy as np
from osgeo import gdal, osr

gdal.UseExceptions()
out = sys.argv[1]
g = json.load(open(out + ".json"))
z = np.fromfile(out + ".f32", "<f4").reshape(g["rows"], g["cols"])
ds = gdal.GetDriverByName("GTiff").Create(out + ".tif", g["cols"], g["rows"], 1, gdal.GDT_Float32,
                                          ["COMPRESS=DEFLATE", "TILED=YES"])
c = g["cell"]
ds.SetGeoTransform([g["east"] - c / 2, c, 0, g["north"] + c / 2, 0, -c])
srs = osr.SpatialReference()
srs.ImportFromEPSG(g["epsg"])
ds.SetProjection(srs.ExportToWkt())
ds.GetRasterBand(1).WriteArray(z)
