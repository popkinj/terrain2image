#!/usr/bin/env bash
set -euo pipefail

# Deploys the browser playground (web/ + pkg/) to its own S3 bucket and
# invalidates CloudFront. Adapted from the Skywatch deploy.sh.
#
# Usage:
#   ./deploy.sh              # deploy
#   ./deploy.sh --dry-run    # show what would change; uploads, deletes and invalidates nothing
#
# Bucket layout:
#   web/*  -> s3://$BUCKET/        (index.html, js/, data/, ...)
#   pkg/*  -> s3://$BUCKET/pkg/    (wasm-pack output)
#
# One-time AWS setup is in web/SETUP.md, or by tools/aws-setup.sh, which
# records the bucket, distribution and hostname in deploy.env.

BUCKET="REPLACE-ME-playground-bucket"
DISTRIBUTION_ID="REPLACE-ME-DISTRIBUTION-ID"
SITE_HOST="REPLACE-ME.example.com"        # the playground hostname, no scheme

# tools/aws-setup.sh records what it created in deploy.env; that wins over the
# placeholders above.
if [[ -f "$(dirname "${BASH_SOURCE[0]}")/deploy.env" ]]; then
  # shellcheck disable=SC1091
  source "$(dirname "${BASH_SOURCE[0]}")/deploy.env"
  BUCKET="${BUCKET_MADE:-$BUCKET}"
  SITE_HOST="${SITE_HOST_MADE:-$SITE_HOST}"
fi

# Cache policy for deployed code. HTML/JS/WASM ship under STABLE, un-hashed
# filenames, so with no explicit header browsers heuristically cache them and
# can keep running an old build after a deploy (the stale-WASM failure Skywatch
# hit in June 2026).
#   no-cache -> the browser may store the file but MUST revalidate via ETag
#               before reuse: unchanged => cheap 304, changed => refetched.
CACHE_CONTROL="no-cache"

DRY_RUN=0
case "${1:-}" in
  "") ;;
  --dry-run) DRY_RUN=1 ;;
  *) echo "usage: $0 [--dry-run]" >&2; exit 2 ;;
esac

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# Refuse to run until the placeholders have been replaced.
if [[ "$BUCKET" == REPLACE-ME* || "$DISTRIBUTION_ID" == REPLACE-ME* || "$SITE_HOST" == REPLACE-ME* ]]; then
  echo "✘ BUCKET, DISTRIBUTION_ID and SITE_HOST at the top of deploy.sh are still placeholders." >&2
  echo "  Fill them in after the one-time AWS setup (web/SETUP.md)." >&2
  exit 2
fi

# Files we never want uploaded.
EXCLUDES=(
  --exclude '.*'
  --exclude '*/.*'
  --exclude '*.md'
  --exclude '__pycache__/*'
  --exclude 'node_modules/*'
)

DRY=()
if [[ $DRY_RUN -eq 1 ]]; then
  DRY=(--dryrun)
  echo "⚠  DRY RUN — nothing will be uploaded, deleted or invalidated."
fi

invalidation_paths=()

sync_dir() {
  local src="$1" dst="$2"; shift 2
  local extra_excludes=("$@")
  # SYMLINK TRIPWIRE. `aws s3 sync` follows symlinks. A setup leftover such as
  # `pkg/pkg -> .` once made the Skywatch deploy upload hundreds of junk objects
  # and die half-way, leaving prod half-deployed. Nothing deployable is ever a
  # symlink here, so fail loudly before touching S3.
  local links
  links=$(find "$REPO_ROOT/$src" -type l -not -path '*/node_modules/*' 2>/dev/null || true)
  if [[ -n "$links" ]]; then
    echo "✘ refusing to deploy $src/: symlink(s) present (aws s3 sync would follow them):" >&2
    echo "$links" | sed 's/^/    /' >&2
    echo "  Remove them (they are per-machine setup leftovers, not deployable files) and re-run." >&2
    exit 2
  fi
  echo "→ syncing $src/  →  s3://$BUCKET/${dst}"
  # --cache-control stamps every UPLOADED (changed) object; unchanged objects
  # keep their existing header, which is fine because they are unchanged. The
  # .wasm is additionally re-stamped on every deploy, by restamp_wasm.
  aws s3 sync "$REPO_ROOT/$src/" "s3://$BUCKET/${dst}" \
    --delete \
    --cache-control "$CACHE_CONTROL" \
    "${EXCLUDES[@]}" \
    ${extra_excludes[@]+"${extra_excludes[@]}"} \
    ${DRY[@]+"${DRY[@]}"}
  invalidation_paths+=("/${dst}*")

}

restamp_wasm() {
  # aws s3 sync uploads .wasm as application/octet-stream; re-stamp in place so
  # browsers can use WebAssembly.instantiateStreaming. --metadata-directive
  # REPLACE rewrites ALL metadata, so --cache-control is re-asserted too.
  # Runs once, after every sync: a re-stamp makes the object newer than the local
  # file, and a later sync would then skip a rebuilt .wasm of the same size.
  if [[ $DRY_RUN -eq 1 ]]; then
    echo "  (dry run) would re-stamp Content-Type application/wasm on every .wasm in s3://$BUCKET/"
    return 0
  fi
  local wasm_files
  wasm_files=$(aws s3 ls "s3://$BUCKET/" --recursive | awk '/\.wasm$/ {print $4}')
  if [[ -n "$wasm_files" ]]; then
    while IFS= read -r key; do
      echo "  fixing Content-Type + cache-control: s3://$BUCKET/$key"
      aws s3 cp "s3://$BUCKET/$key" "s3://$BUCKET/$key" \
        --metadata-directive REPLACE \
        --content-type application/wasm \
        --cache-control "$CACHE_CONTROL" \
        --no-progress > /dev/null
    done <<< "$wasm_files"
  fi
}

[[ -d "$REPO_ROOT/web" ]] || { echo "✘ web/ not found" >&2; exit 2; }
[[ -d "$REPO_ROOT/pkg" ]] || { echo "✘ pkg/ not found (build the wasm package first)" >&2; exit 2; }

# web/ goes to the bucket root; its sync must not --delete the pkg/ prefix,
# which belongs to the second sync.
sync_dir "web" "" --exclude 'pkg/*'
sync_dir "pkg" "pkg/"
restamp_wasm

# Provenance — DIAGNOSTIC ONLY, no gate. Records WHICH build went out. Every
# call is guarded so a missing repo can never fail a deploy; explicit `if`s
# rather than `&&` chains because a false `[[ ]]` in an && list aborts under set -e.
print_provenance() {
  if git -C "$REPO_ROOT" rev-parse --git-dir >/dev/null 2>&1; then
    local sha desc porcelain
    sha=$(git -C "$REPO_ROOT" rev-parse --short HEAD 2>/dev/null || echo unknown)
    desc=$(git -C "$REPO_ROOT" describe --tags --always 2>/dev/null || echo unknown)
    porcelain=$(git -C "$REPO_ROOT" status --porcelain 2>/dev/null || echo "")
    if [[ -n "$porcelain" ]]; then
      echo "  build: $sha ($desc)  ⚠ DIRTY TREE — uncommitted changes went out in this deploy"
    else
      echo "  build: $sha ($desc)  clean"
    fi
  else
    echo "  build: (not a git checkout — provenance unavailable)"
  fi
}

if [[ $DRY_RUN -eq 1 ]]; then
  echo
  echo "✔ dry run complete. Would invalidate: ${invalidation_paths[*]}"
  print_provenance
  exit 0
fi

echo "→ invalidating CloudFront paths: ${invalidation_paths[*]}"
invalidation_id=$(aws cloudfront create-invalidation \
  --distribution-id "$DISTRIBUTION_ID" \
  --paths "${invalidation_paths[@]}" \
  --query 'Invalidation.Id' \
  --output text)
echo "  invalidation: $invalidation_id"

echo
echo "✔ deployed: https://$SITE_HOST/"
print_provenance

# Post-deploy check against the live site. A failure here means the deploy
# above IS LIVE — fix forward or redeploy the previous build.
echo
echo "→ waiting for CloudFront invalidation $invalidation_id to complete…"
if ! aws cloudfront wait invalidation-completed --distribution-id "$DISTRIBUTION_ID" --id "$invalidation_id"; then
  echo "⚠  invalidation $invalidation_id still in progress — checking anyway; a failure may be a stale edge cache."
fi

fail=0
check() {  # check <label> <url> <expected-status> <header-regex> [curl args...]
  local label="$1" url="$2" want="$3" hdr="$4"; shift 4
  local out code
  out=$(curl -sS -m 30 -D - -o /dev/null -w 'HTTP_CODE=%{http_code}' "$@" "$url" 2>&1) || true
  code=$(sed -n 's/.*HTTP_CODE=\([0-9]*\).*/\1/p' <<< "$out")
  if [[ "$code" == "$want" ]] && { [[ -z "$hdr" ]] || grep -qiE "$hdr" <<< "$out"; }; then
    echo "  ok   $label ($code)"
  else
    echo "  FAIL $label: got ${code:-none}, wanted $want${hdr:+ with header matching /$hdr/}" >&2
    fail=1
  fi
}

echo "→ post-deploy check: https://$SITE_HOST/"
check "index page"            "https://$SITE_HOST/"                       200 'content-type: text/html'
check "tile mask (GLO-90)"    "https://$SITE_HOST/data/cop90-tiles.bin"   200 ''
check "DEM proxy, GLO-90 range" \
  "https://$SITE_HOST/Copernicus_DSM_COG_30_N49_00_W124_00_DEM/Copernicus_DSM_COG_30_N49_00_W124_00_DEM.tif" \
  206 'content-range: bytes 0-15/' -r 0-15
check "DEM proxy, GLO-30 range" \
  "https://$SITE_HOST/Copernicus_DSM_COG_10_N49_00_W124_00_DEM/Copernicus_DSM_COG_10_N49_00_W124_00_DEM.tif" \
  206 'content-range: bytes 0-15/' -r 0-15
# Every deployed .wasm must be served as application/wasm.
wasm_keys=$(aws s3 ls "s3://$BUCKET/pkg/" --recursive | awk '/\.wasm$/ {print $4}')
while IFS= read -r key; do
  [[ -n "$key" ]] && check "$key" "https://$SITE_HOST/$key" 200 'content-type: application/wasm'
done <<< "$wasm_keys"

if [[ $fail -ne 0 ]]; then
  echo >&2
  echo "✘ POST-DEPLOY CHECK FAILED — the deploy above IS LIVE. Read the FAIL lines above." >&2
  exit 1
fi
