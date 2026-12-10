#!/usr/bin/env bash
# Timing matrix + identity checks for GA. Writes bench.jsonl, progressive.jsonl and identity.txt.
set -uo pipefail
cd "${GA_DIR:-$(dirname "$0")}"  # holds win/, cmp/ and the terrain2image-after binary
mkdir -p cmp
: > bench.jsonl; : > progressive.jsonl; : > identity.txt
echo "load before: $(cat /proc/loadavg)" >> identity.txt
native() { # name w h spp threads; time as the program reports it (includes reading the window)
  local s; s=$(RAYON_NUM_THREADS=$5 ./terrain2image-after win/$1.toml -o cmp/$1-cli-$2x$3-s$4.png --width $2 --height $3 --spp $4 2>&1 | grep -o 'in [0-9.]* s' | grep -o '[0-9.]*')
  echo "{\"name\":\"$1\",\"w\":$2,\"h\":$3,\"spp\":$4,\"native_threads\":$5,\"wall_s\":${s:-null}}" >> bench.jsonl
}
for n in day-1320 barkley-sound; do
  for cfg in "640 360 1" "1280 720 4" "1600 900 16"; do
    set -- $cfg
    for th in 1 8 16; do native $n $1 $2 $3 $th; done
    for wk in 1 4 8; do
      [[ $3 -eq 16 && $wk -eq 1 ]] && continue
      node cmp.mjs $n $1 $2 $3 $wk >> bench.jsonl
    done
    echo "$n $1x$2 spp$3: $(python3 same.py cmp/$n-cli-$1x$2-s$3.png cmp/$n-wasm-$1x$2-s$3-n4-haze.rgba $1 $2)" >> identity.txt
    echo "$n $1x$2 spp$3 (8 workers): $(python3 same.py cmp/$n-cli-$1x$2-s$3.png cmp/$n-wasm-$1x$2-s$3-n8-haze.rgba $1 $2)" >> identity.txt
  done
  # every stage, small
  for st in colour sun shadows sky water; do
    ./terrain2image-after win/$n.toml -o cmp/$n-cli-st-$st.png --width 480 --height 270 --spp 2 --stage $st >/dev/null 2>&1
    node cmp.mjs $n 480 270 2 3 $st >/dev/null
    echo "$n stage=$st: $(python3 same.py cmp/$n-cli-st-$st.png cmp/$n-wasm-480x270-s2-n3-$st.rgba 480 270)" >> identity.txt
  done
  # one pool kept through changes of time, camera, size, exaggeration and nodata_fill
  node cmp.mjs reuse $n >> identity.txt
  # a superseded render, a scene that can't be drawn, a new DEM part-way
  node cmp.mjs cancel $n >> identity.txt
  node cmp.mjs progressive $n 8 >> progressive.jsonl
done
echo "load after: $(cat /proc/loadavg)" >> identity.txt
echo bench done
