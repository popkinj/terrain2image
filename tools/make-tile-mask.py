#!/usr/bin/env python3
"""Build the Copernicus DEM tile-existence masks used by the playground.

Downloads each bucket's tileList.txt and writes:
    web/data/cop90-tiles.bin   (GLO-90, bucket copernicus-dem-90m)
    web/data/cop30-tiles.bin   (GLO-30, bucket copernicus-dem-30m)

Format: 360 x 180 bits = 8100 bytes. Bit index (lat+90)*360 + (lon+180) for the
tile whose south-west corner is (lat, lon) in whole degrees (S and W negative);
least-significant bit first within each byte.
"""
import os
import re
import urllib.request

OUT = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "web", "data")
PRODUCTS = {
    "cop90-tiles.bin": "https://copernicus-dem-90m.s3.amazonaws.com/tileList.txt",
    "cop30-tiles.bin": "https://copernicus-dem-30m.s3.amazonaws.com/tileList.txt",
}
KEY = re.compile(r"Copernicus_DSM_COG_\d+_([NS])(\d{2})_00_([EW])(\d{3})_00_DEM")


def main():
    os.makedirs(OUT, exist_ok=True)
    for name, url in PRODUCTS.items():
        with urllib.request.urlopen(url, timeout=120) as r:
            lines = [l.strip() for l in r.read().decode().splitlines() if l.strip()]
        mask = bytearray(360 * 180 // 8)
        for l in lines:
            m = KEY.search(l)
            if not m:
                raise SystemExit(f"{name}: unparsable line {l!r}")
            lat = int(m[2]) * (1 if m[1] == "N" else -1)
            lon = int(m[4]) * (1 if m[3] == "E" else -1)
            i = (lat + 90) * 360 + (lon + 180)
            mask[i >> 3] |= 1 << (i & 7)
        with open(os.path.join(OUT, name), "wb") as f:
            f.write(mask)
        count = sum(bin(b).count("1") for b in mask)
        print(f"{name}: {len(lines)} lines in tileList.txt, {count} bits set, {len(mask)} bytes")


if __name__ == "__main__":
    main()
