# Playground hosting: one-time AWS setup

Static files in a private S3 bucket, served by CloudFront. Elevation data is
read from the public Copernicus DEM buckets through two extra CloudFront
origins, so the browser only ever talks to one hostname and no CORS headers are
needed. `deploy.sh` (repo root) handles every deploy after this setup.

Placeholders used below:

- `<SUBDOMAIN>.littleearth.ca` is the playground hostname (not decided)
- `<BUCKET>` is the new bucket name
- `<DIST_ID>` is the CloudFront distribution ID
- `<ACCOUNT_ID>` is the AWS account ID

Statuses: "(verified)" means checked against the AWS documentation page named
in "Sources" at the end, on 2026-12-10. "(UNVERIFIED)" means not confirmed.


## 1. S3 bucket (private)

- S3 console, Create bucket
  - Name `<BUCKET>`, a new bucket
  - Region: any; the same region as Skywatch is fine
  - Block all public access: leave ON (all four boxes)
  - Versioning, encryption: defaults
- Do not enable static website hosting (OAC does not work with the website
  endpoint; verified).

## 2. Distribution, Origin Access Control

- CloudFront console, Create distribution
  - Origin domain: pick `<BUCKET>` from the list (the S3 REST endpoint, e.g.
    `<BUCKET>.s3.<region>.amazonaws.com`)
  - Origin access: "Origin access control settings (recommended)" (verified).
    Create a new OAC; signing behaviour "Sign requests (recommended)"
    (verified)
  - Default cache behaviour
    - Viewer protocol policy: Redirect HTTP to HTTPS
    - Allowed methods: GET, HEAD
    - Cache policy: `CachingOptimized`
      (ID `658327ea-f89d-4fab-a63d-7e88639e58f6`, verified)
    - Origin request policy: none needed
  - Default root object: `index.html`
  - Alternate domain name (CNAME) and certificate: set after step 4
- Bucket policy: CloudFront shows a "Copy policy" banner after creation. The
  documented shape is (verified):

```json
{
  "Version": "2012-10-17",
  "Statement": [
    {
      "Sid": "AllowCloudFrontServicePrincipalReadOnly",
      "Effect": "Allow",
      "Principal": { "Service": "cloudfront.amazonaws.com" },
      "Action": "s3:GetObject",
      "Resource": "arn:aws:s3:::<BUCKET>/*",
      "Condition": {
        "StringEquals": {
          "AWS:SourceArn": "arn:aws:cloudfront::<ACCOUNT_ID>:distribution/<DIST_ID>"
        }
      }
    }
  ]
}
```

  Paste it into the bucket's Permissions, Bucket policy. Read-only for
  CloudFront; uploads are done by your own IAM credentials via `deploy.sh`.
- If you ever need to read objects as a listing: with only `s3:GetObject`, a
  missing key returns 403, not 404, to viewers. (UNVERIFIED in this exact
  setup; it is S3's documented behaviour without `s3:ListBucket`.)

## 3. Two extra origins and behaviours (the DEM proxy)

Both Copernicus buckets are public and live in `eu-central-1` (verified from
the Registry of Open Data on AWS; no account needed, no requester-pays
mention). Add to the same distribution:

- Origins tab, Create origin (twice)
  - Origin domain `copernicus-dem-90m.s3.eu-central-1.amazonaws.com`
  - Origin domain `copernicus-dem-30m.s3.eu-central-1.amazonaws.com`
  - For each: Origin access = "Public" (verified: "Choose Public if the
    Amazon S3 bucket origin is publicly accessible"). Do not attach your OAC;
    that would sign requests for a bucket you do not own and fail.
  - Leave Origin path empty. The key in the request URL is the key in the
    bucket, so nothing needs rewriting.
- Behaviours tab, Create behaviour (twice). The product name and the pixel
  size are inverted from what you might expect: the number in the key is
  arc-seconds, so `_30_` is the 90 m product and `_10_` is the 30 m product.
  - Path pattern `/Copernicus_DSM_COG_30_*` -> origin
    `copernicus-dem-90m...`
  - Path pattern `/Copernicus_DSM_COG_10_*` -> origin
    `copernicus-dem-30m...`
  - Each: Viewer protocol policy Redirect HTTP to HTTPS; Allowed methods
    GET, HEAD (leave OPTIONS off); Cache policy `CachingOptimized`
    (or `CachingOptimizedForUncompressedObjects`,
    ID `b2884449-e4de-46a7-ac36-70bc7f1ddd6d`, which is identical but
    switches compression off; verified)
  - Order: these specific patterns must be listed above the default `*`
    behaviour. CloudFront uses the first match and the default behaviour is
    always processed last (verified). Order only matters between
    overlapping patterns; these two do not overlap each other.
- Why no CORS configuration: the page requests
  `https://<SUBDOMAIN>.littleearth.ca/Copernicus_DSM_COG_...tif`, the same
  origin as the page, so the browser applies no CORS check. (Reasoning from
  the same-origin rule; not tested against a live distribution: UNVERIFIED
  until the first deploy.)
- Range requests (verified from the "range GETs" page)
  - The `Range` header is not part of the `CachingOptimized` cache key
    (that policy includes no headers except normalised `Accept-Encoding`).
    CloudFront handles ranges itself: it serves a range from cache if it has
    the object or that part, and otherwise asks the origin (possibly for a
    larger range) and caches what comes back. S3 supports range GETs.
  - A request whose ranges are unordered, overlapping or invalid gets a 200
    with the full object, so the client should send one simple range, or
    ascending, non-overlapping ranges.
  - `image/tiff` is not on CloudFront's compressible content-type list
    (checked on the compression page), so the Accept-Encoding part of the
    cache key does not split the cache for these files.
  - UNVERIFIED: how well partial-range cache hits behave under many small
    ragged ranges of a 30 MB COG in practice. The first real session will
    show it: `x-cache: Hit from cloudfront` on repeat requests is the check.
- Missing tiles (ocean) return an error from the bucket. The dev server saw
  404 for a missing key; through CloudFront a missing key in a public bucket
  should also come back 404 (UNVERIFIED). The page should use
  `web/data/cop90-tiles.bin` and `cop30-tiles.bin` to avoid asking for tiles
  that do not exist.

## 4. Certificate and hostname

- ACM, Request certificate, **in us-east-1 (N. Virginia)**. CloudFront only
  uses ACM certificates from that region (verified).
  - Domain `<SUBDOMAIN>.littleearth.ca`, validation method DNS
  - ACM shows a CNAME name and value to create for validation
- DNS host: add that validation CNAME record exactly as shown. Wait
  for the certificate status "Issued" (UNVERIFIED how long; usually
  minutes).
- CloudFront distribution, Settings, Edit
  - Alternate domain name: `<SUBDOMAIN>.littleearth.ca`
  - Custom SSL certificate: choose the ACM one
- DNS host: add a CNAME for `<SUBDOMAIN>` pointing at the
  distribution's `dNNNNNNNNNNNN.cloudfront.net` domain (shown on the
  distribution page).
- Console field labels in this section are written from the documented
  flow, not clicked through: UNVERIFIED wording.

## 5. Fill in deploy.sh and deploy

- Edit the three placeholders at the top of `deploy.sh`: `BUCKET`,
  `DISTRIBUTION_ID`, `SITE_HOST`.
- Needs the AWS CLI with credentials that may write to `<BUCKET>` and call
  `cloudfront:CreateInvalidation` and `cloudfront:GetInvalidation` on the
  distribution.
- Build the wasm package first (`pkg/` must exist), then
  `./deploy.sh --dry-run`, then `./deploy.sh`.

## Cost note (pay-as-you-go prices, read 2026-12-10)

From the CloudFront pay-as-you-go pricing page:

- Always-free tier, per month: 1 TB data transfer out to the internet and
  10,000,000 HTTP/HTTPS requests
- Beyond that, United States / Mexico / Canada edges: next 9 TB at $0.085/GB;
  HTTPS requests $0.0100 per 10,000
- Origin fetches from AWS origins (S3) to CloudFront: free
  (page: "Free for origin fetches from any AWS origin such as Amazon S3").
  UNVERIFIED whether that sentence also covers fetches from another
  account's public bucket; the S3 side of that traffic is billed to the
  bucket owner, not to you, as best I can tell, but I did not find a page
  saying so.
- S3 for the app files: a few MB of storage and the GETs from cache misses,
  cents per month. Not priced here (S3 pricing page not checked).

Per-view figures are **measured** by the playground work (table in
`dev/cop/README.md` on the `wasm-playground` branch): about 3.5 to 9.5 MB with
a 1024-cell window and 12 to 23 MB with a 2048-cell window (GLO-90), roughly
4 to 55 tile requests plus as many 16 KB header requests per view. The
examples below use 4 MB and 25 MB per view and about 10 to 110 requests per
view (add roughly 1 to 2 MB of page and wasm on a first visit):

- 10,000 views a month: 40 GB at 4 MB, 250 GB at 25 MB. Both inside the free
  1 TB. No charge.
- Free transfer runs out at about 250,000 views a month at 4 MB, or about
  40,000 at 25 MB (1 TB = 1,024 GB).
- 100,000 views a month at 4 MB: about 400 GB, free. At 25 MB: about 2.5 TB,
  so roughly 1.5 TB billable, about $130 (1,536 GB at $0.085).
- Requests: 10 to 110 per view. At 100,000 views that is 1 to 11 million, so
  the 10 million free requests are reached only at the top of the range; the
  overage is then about $0.01 per 10,000 (about $1 per million).
- Repeat views of the same tile hit the edge cache, so real transfer to
  viewers is unchanged but traffic to the Copernicus buckets falls.
- CloudFront also now sells flat-rate plans (a $0 Free plan lists 100 GB and
  1M requests per month with no overage charges). Whether that plan supports
  extra origins and these behaviours is UNVERIFIED. Pay-as-you-go is what the
  numbers above assume.
- Exact bills depend on viewer location and price class (UNVERIFIED which
  price class Skywatch uses); prices outside North America are higher.

## Open questions for you

- Hostname: `<SUBDOMAIN>` is not decided.
- Cross-origin isolation (COOP/COEP) is not needed: the playground uses plain
  workers, each with its own copy of the data, and no SharedArrayBuffer or
  wasm threads.

## Sources (all read 2026-12-10)

- Restrict access to an S3 origin (OAC, bucket policy):
  https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/private-content-restricting-access-to-s3.html
- Origin settings ("Origin access": OAC or Public):
  https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/DownloadDistValuesOrigin.html
- Cache behaviour settings (path pattern order, default last):
  https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/DownloadDistValuesCacheBehavior.html
- Managed cache policies (names, IDs, cache key):
  https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/using-managed-cache-policies.html
- Range GETs:
  https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/RangeGETs.html
- Compressed files (content types):
  https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/ServingCompressedFiles.html
- ACM region for CloudFront:
  https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/cnames-and-https-requirements.html
- CloudFront pricing:
  https://aws.amazon.com/cloudfront/pricing/pay-as-you-go/ and
  https://aws.amazon.com/cloudfront/pricing/
- Copernicus DEM bucket regions:
  https://registry.opendata.aws/copernicus-dem/
