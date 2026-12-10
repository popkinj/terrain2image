#!/usr/bin/env bash
# Usage: render-all.sh <binary> <outdir>
# Renders every scenes/littleearth/*.toml small, logs timings, writes md5s.
set -uo pipefail
bin=$(realpath "$1"); out=$(realpath -m "$2")
mkdir -p "$out"
cd "${REPO:-$(git -C "$(dirname "$0")" rev-parse --show-toplevel)}"  # any worktree; needs the data symlink
for s in scenes/littleearth/*.toml; do
  n=$(basename "$s" .toml)
  if "$bin" "$s" -o "$out/$n.png" --width 400 --spp 2 2>"$out/$n.log"; then
    grep -o "in [0-9.]* s" "$out/$n.log" | sed "s/^/$n\t/" >> "$out/timings.tsv"
  else
    echo "$n FAILED" >> "$out/timings.tsv"
  fi
done
(cd "$out" && md5sum *.png > md5.txt)
echo done
