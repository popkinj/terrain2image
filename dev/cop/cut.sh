#!/usr/bin/env bash
# Cut a window with the cop_window example, downloading any tile it asks for into
# dev/cop-cache first. Same arguments as the example, without CACHE:
#   dev/cop/cut.sh PRODUCT LON LAT HEADING AHEAD CELLS CELL OUT [SEA]
# Tiles the bucket doesn't have (open ocean) are treated as sea, using a mask built from
# the 404s, so no tile mask file is needed.
set -euo pipefail
cd "$(dirname "$0")/../.."
bin=target/release/examples/cop_window
[ -x "$bin" ] || cargo build --release --example cop_window
cache=dev/cop-cache
product=$1
case $product in
  glo90) bucket=https://copernicus-dem-90m.s3.amazonaws.com ;;
  glo30) bucket=https://copernicus-dem-30m.s3.amazonaws.com ;;
  *) echo "PRODUCT is glo90 or glo30" >&2; exit 2 ;;
esac
mask=$cache/absent-$product.bin
[ -f "$mask" ] || python3 -c "import sys; open(sys.argv[1],'wb').write(b'\xff'*8100)" "$mask"
while :; do
  if out=$("$bin" "${@:1:7}" "$cache" "$8" "${9:-none}" "$mask" 2>&1); then
    echo "$out"; exit 0
  fi
  key=$(sed -n 's/^Error: \(Copernicus[^ ]*\) is not in .*/\1/p' <<<"$out")
  [ -n "$key" ] || { echo "$out" >&2; exit 1; }
  file=$cache/${key##*/}
  code=$(curl -s -o "$file.part" -w '%{http_code}' "$bucket/$key")
  if [ "$code" = 200 ]; then
    mv "$file.part" "$file"
  elif [ "$code" = 404 ]; then
    rm -f "$file.part"
    # Clear this tile's bit in the mask.
    python3 - "$mask" "$key" <<'PY'
import re, sys
m = bytearray(open(sys.argv[1], "rb").read())
ns, lat, ew, lon = re.search(r"_([NS])(\d+)_00_([EW])(\d+)_00_DEM/", sys.argv[2]).groups()
lat, lon = int(lat) * (1 if ns == "N" else -1), int(lon) * (1 if ew == "E" else -1)
bit = (lat + 90) * 360 + lon + 180
m[bit // 8] &= ~(1 << (bit % 8)) & 0xFF
open(sys.argv[1], "wb").write(m)
PY
  else
    rm -f "$file.part"; echo "$bucket/$key: HTTP $code" >&2; exit 1
  fi
done
