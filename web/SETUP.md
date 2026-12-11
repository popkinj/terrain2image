# Playground hosting: one-time AWS setup

Static files in a private S3 bucket, served by CloudFront. Elevation data is
read from the public Copernicus DEM buckets through two extra CloudFront
origins, so the browser only ever talks to one hostname and no CORS headers are
needed. `deploy.sh` (repo root) handles every deploy after this setup.

**As built (2026-12-11):** the playground is live at
https://terrain2image.littleearth.ca/. It was set up with
`tools/aws-setup.sh`, which does steps 1 to 4 below from the command line
(`plan` prints what each step would send and calls nothing; then `whoami`,
`cert`, `cert-status`, `bucket`, `distribution`, `status`) and records what it
made in the gitignored `deploy.env`. The console steps below describe the same
setup by hand. Bucket region `ca-west-1`, price class `PriceClass_100`
(North America and Europe edges).

Placeholders used below:

- `terrain2image.littleearth.ca` is the playground hostname
- `terrain2image` is the new bucket name
- `<DIST_ID>` is the CloudFront distribution ID
- `<ACCOUNT_ID>` is the AWS account ID

Statuses: "(verified)" means checked against the AWS documentation page named
in "Sources" at the end, on 2026-12-10. "(UNVERIFIED)" means not confirmed.
"(seen live)" means checked against the running site on 2026-12-11.


## 1. S3 bucket (private)

- S3 console, Create bucket
  - Name `terrain2image`, a new bucket
  - Region: any; `ca-west-1` is used
  - Block all public access: leave ON (all four boxes)
  - Versioning, encryption: defaults
- Do not enable static website hosting (OAC does not work with the website
  endpoint; verified).

## 2. Distribution, Origin Access Control

- CloudFront console, Create distribution
  - Origin domain: pick `terrain2image` from the list (the S3 REST endpoint, e.g.
    `terrain2image.s3.<region>.amazonaws.com`)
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
      "Resource": "arn:aws:s3:::terrain2image/*",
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
  missing key returns 403, not 404, to viewers (seen live).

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
  `https://terrain2image.littleearth.ca/Copernicus_DSM_COG_...tif`, the same
  origin as the page, so the browser applies no CORS check (seen live: the
  page draws with no CORS configuration anywhere).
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
  - Seen live: a repeated range request, and a different range of a tile
    already fetched, both come back `206` with `x-cache: Hit from cloudfront`.
    How well this holds under many ragged ranges from many visitors has not
    been measured.
- Missing tiles (ocean) return an error from the bucket. The dev server saw
  404 for a missing key, and through CloudFront it is also 404 (seen live).
  The page uses `web/data/cop90-tiles.bin` and `cop30-tiles.bin` to avoid
  asking for tiles that do not exist.

## 4. Certificate and hostname

- ACM, Request certificate, **in us-east-1 (N. Virginia)**. CloudFront only
  uses ACM certificates from that region (verified).
  - Domain `terrain2image.littleearth.ca`, validation method DNS
  - ACM shows a CNAME name and value to create for validation
- DNS host: add that validation CNAME record exactly as shown. Wait
  for the certificate status "Issued" (UNVERIFIED how long; usually
  minutes).
- CloudFront distribution, Settings, Edit
  - Alternate domain name: `terrain2image.littleearth.ca`
  - Custom SSL certificate: choose the ACM one
- DNS host: add a CNAME for `terrain2image` pointing at the
  distribution's `dNNNNNNNNNNNN.cloudfront.net` domain (shown on the
  distribution page).
- Console field labels in this section are written from the documented
  flow, not clicked through: UNVERIFIED wording.

## 5. Fill in deploy.sh and deploy

- `deploy.sh` reads the bucket, distribution ID and hostname from
  `deploy.env` beside it, which `tools/aws-setup.sh` writes. `deploy.env` is
  gitignored, so copy it into any other checkout you deploy from. After a
  setup by hand, write it yourself with `BUCKET_MADE`, `SITE_HOST_MADE` and
  `DISTRIBUTION_ID`, or edit the three placeholders at the top of `deploy.sh`.
- Needs the AWS CLI with credentials that may write to `terrain2image` and call
  `cloudfront:CreateInvalidation` and `cloudfront:GetInvalidation` on the
  distribution.
- Build the wasm package first (`pkg/` must exist:
  `wasm-pack build --target web --no-default-features --features wasm`), then
  `./deploy.sh --dry-run`, then `./deploy.sh`.
- A deploy syncs `web/` and `pkg/` (never `*.md` or dotfiles), stamps the
  `.wasm` as `application/wasm`, sends everything with
  `Cache-Control: no-cache`, invalidates the distribution and then fetches the
  live site to check it.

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

Per-view figures are **measured** on the page as shipped (one 1280 by 720
picture per press of Refresh): 7 to 29 MB of elevation data in 4 to 26
requests for the built-in places, and up to about 180 requests for the widest
view. The window-by-window table is in `dev/cop/README.md`. The examples below
use 8 MB and 25 MB per view (add roughly 1 MB of page and wasm on a first
visit):

- 10,000 views a month: 80 GB at 8 MB, 250 GB at 25 MB. Both inside the free
  1 TB. No charge.
- Free transfer runs out at about 125,000 views a month at 8 MB, or about
  40,000 at 25 MB (1 TB = 1,024 GB).
- 100,000 views a month at 8 MB: about 800 GB, free. At 25 MB: about 2.5 TB,
  so roughly 1.5 TB billable, about $130 (1,536 GB at $0.085).
- Requests: 4 to 180 per view, usually under 30. At 100,000 views that is
  usually under 3 million, inside the 10 million free requests; the overage is
  about $0.01 per 10,000 (about $1 per million).
- Repeat views of the same tile hit the edge cache, so real transfer to
  viewers is unchanged but traffic to the Copernicus buckets falls.
- CloudFront also now sells flat-rate plans with no overage charges; see
  "Abuse and cost limits" below. Pay-as-you-go is what the numbers above
  assume.
- Exact bills depend on viewer location and price class (this distribution
  uses `PriceClass_100`); prices outside North America are higher.

## Abuse and cost limits

Worry: someone scripts thousands of distinct tile requests through the
distribution and runs up the CloudFront bill. Written 2026-12-11. "(verified)"
here means a page named under Sources was read that day; quoted words are the
page's. Console labels not marked are from memory and may differ.

**State on 2026-12-11:** the distribution has no web ACL attached and the
account has no budget, so neither limit below is in place yet.

### Recommendation: spend nothing

The aim is a lower bill, so the paid web ACL in A and B is **not**
recommended. Two routes cost $0:

1. **CloudFront Free flat-rate plan** (first choice, see B). $0 a month, "No
   overage charges", and the WAF with IP-based rate limiting is included, so
   the rule in A can be added at no charge. Traffic cannot raise the bill.
   Check two things when setting it up: that the plan accepts three origins,
   and what AWS does once the 100 GB / 1M request allowance is passed.
2. **Pay-as-you-go with no WAF.** The always-free 1 TB and 10M requests a
   month cover roughly 40,000 to 125,000 views. Add only the free budget
   alert in C. The bill is $0 in normal use but open-ended under abuse, and
   the alert is hours late.

Section A describes the rate rule for route 1. The pay-as-you-go WAF prices
in B are kept only so the paid option is on record.

### A. WAF web ACL with a per-IP rate limit

- Where it lives
  - Console: WAF & Shield, Web ACLs, Create web ACL (verified; the newer
    console calls it "Resources & protection packs (web ACLs)", "Add
    protection pack (web ACL)")
    - Resource type: "Amazon CloudFront distributions". The Region is then
      "hard-coded to the US East (N. Virginia) Region, us-east-1" (verified)
    - Name e.g. `playground-rate-limit`
    - Associated AWS resources, "Add AWS resources": the playground
      distribution (verified)
    - Default action: Allow (the choices are Block or Allow, verified; the
      rate rule below does the blocking)
- The rule
  - Add rules, Add my own rules, Rule builder
    - Type: Rate-based rule
    - Aggregation: Source IP address (the default, verified)
    - Evaluation window: 5 minutes. Allowed: 1, 2, 5 and 10 minutes, 5 the
      default (verified)
    - Rate limit: **2000** requests per 5 minutes (lowest allowed is 10,
      verified)
    - Scope-down statement, two conditions joined by OR: URI path starts
      with `/Copernicus_DSM_COG_10_` or `/Copernicus_DSM_COG_30_`.
      Scope-down statements are supported (verified); that "URI path starts
      with" is one of the allowed matches is UNVERIFIED.
    - Action: Count first, then Block. Any action except Allow is permitted
      (verified).
- Why 2000 per 5 minutes
  - A view makes about 5 to 30 requests, up to about 180 for the widest
    view. Ten widest views in five minutes is 1,800, so 2000 is above any
    plausible person; ten ordinary views is about 300.
  - It is a ceiling, not a promise of cheap: 2000 per 5 minutes is about 7 a
    second per address. Tighten to 1000 if you prefer.
  - The limit is approximate: WAF "does not guarantee an exact limit
    match", and requests can run too fast "for up to several minutes before
    AWS WAF detects and rate limits them... Usually, this delay is below 30
    seconds" (verified).
  - A shared address (office, school, mobile carrier) pools its users into
    one count. That is the main way the limit could hit real people.
- Scope the rule to the two Copernicus paths, not all requests (my
  recommendation): page files are a handful of small cached requests, and
  the tile paths are where many-request abuse would land.
- Count before Block
  - Count "doesn't limit the rate of requests" (verified). Leave it a few
    days, look at the rule's sampled requests and CloudWatch metric, and
    switch to Block when nothing real was counted. The bill is unprotected
    meanwhile.
- What a blocked visitor sees
  - WAF's default Block response is HTTP 403 (UNVERIFIED: no page read gives
    the status).
  - The page's elevation fetch fails and it shows its "couldn't fetch the
    elevation data" message. The visitor is not told it is a rate limit.

### B. What it costs per month

Pay-as-you-go, from https://aws.amazon.com/waf/pricing/ (verified):

- Until 31 January 2027: web ACL "$5.00 per month (prorated hourly)", rule
  "$1.00 per month", "$0.60 per 1 million requests". No extra charge is
  listed for a rate-based rule, and there is no WAF free tier.
- This setup: one web ACL and one rule is **$6.00 a month**, plus $0.60 per
  million requests to the distribution. At 100,000 views a month (1 to 11
  million requests) that is about $6.60 to $12.60.
- From 1 February 2027 the page lists "$0.01 per hour per resource (about
  $7.30 per month)" and $0.60 per million base requests, with web ACLs and
  rules no longer charged and rate-based rules in the base protection. So
  about $7.30 a month plus requests from then.

The alternative: a CloudFront flat-rate plan, from
https://aws.amazon.com/cloudfront/pricing/ and the developer guide page
(verified unless marked):

- Free $0, Pro $15, Business $200, Premium $1,000 a month. Every tier says
  "No overage charges". One distribution per plan; at most 3 Free plans per
  account.
- Included each month: Free 1M requests and 100 GB; Pro 10M requests and
  50 TB. Allowances "are not hard limits". What AWS does to a distribution
  that keeps exceeding them is UNVERIFIED, and it is the thing to find out
  before relying on this.
- The plan covers "The AWS WAF web ACL, custom rules, AWS Managed Rules, and
  request fees", and "IP-based rate limiting" is "Yes" on all four tiers.
  WAF rules allowed: Free 5, Pro 25. Requests blocked by WAF do not count
  toward the allowance.
- Cache behaviours allowed: Free 5, Pro 10. This guide needs 3. The number
  of origins allowed is UNVERIFIED (this guide needs 3).
- How far the allowance goes: at 8 to 23 MB a view, Free's 100 GB is about
  4,000 to 12,000 views a month and its 1M requests about 9,000 to 100,000
  views. Pro's 50 TB is far beyond any expected use.
- What this means: on Pro ($15) the bill cannot be run up by traffic at all,
  and the rate rule is included. On Free the same holds for the bill, but
  a busy launch week could pass the allowance, with the unknown above.
  Pay-as-you-go with WAF is about $6 to $13 and the bill is open-ended.

### C. AWS Budgets alert

- Console (verified): https://console.aws.amazon.com/cost-management/,
  Budgets, Create budget, "Use a template (simplified)", "Monthly cost
  budget". For your own thresholds: "Customize (advanced)", Cost budget.
  - Budget amount: a low figure. Suggest **$20 per month**; it is your
    choice. Lower gives earlier warning and more false alarms.
  - Thresholds can be an absolute value or a percentage, on Actual or
    Forecasted cost (verified). Suggest 50% actual, 100% actual and 100%
    forecasted.
  - Email recipients: `<YOUR_EMAIL>` (up to 10). The address must be
    confirmed through a link that expires after 12 hours (verified).
- Price: "You can monitor and receive notifications on your budgets free of
  charge" (verified).
- It is slow: "AWS Budgets information is updated up to three times a day.
  Updates typically occur 8-12 hours after the previous update" (verified).
  An alert can arrive well after a burst. The rate limit stops traffic; the
  budget only tells you afterwards.
- A budget notifies and stops nothing. Budget actions can apply IAM or SCP
  restrictions at a threshold (verified), but they are extra setup and not
  recommended here.

### D. What this does not protect against

The per-IP limit does nothing against many source addresses that each stay
under it, and it does not make the first fetch of each distinct tile cheaper:
there are tens of thousands of tiles. If the budget alert fires on
pay-as-you-go, the cheap next step is to remove the two Copernicus
behaviours. The page then loses its elevation data but the static site stays
up. Further tightening (a lower rate, CAPTCHA, geo limits) can wait until it
actually happens.

## Open questions for you

- The cost limit: Free flat-rate plan with the rate rule, or a budget alert
  (see "Abuse and cost limits"). Neither is set up yet.
- Security headers: the site sends no `Strict-Transport-Security`,
  `X-Content-Type-Options` or frame protection. CloudFront's managed
  `SecurityHeadersPolicy` response headers policy would add them at no
  charge. Low risk for a static page with no logins; not done.
- The Free plan's unknowns in section B (how many origins it allows, and what
  happens past its allowance).
- Cross-origin isolation (COOP/COEP) is not needed: the playground uses plain
  workers, each with its own copy of the data, and no SharedArrayBuffer or
  wasm threads.

## Sources (read 2026-12-10 unless dated)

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
- Abuse and cost limits section (read 2026-12-11):
  - AWS WAF pricing: https://aws.amazon.com/waf/pricing/
  - CloudFront pricing and flat-rate plans: https://aws.amazon.com/cloudfront/pricing/
    and https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/flat-rate-pricing-plan.html
    (the last third of that page was read only as a summary)
  - Rate-based rules: https://docs.aws.amazon.com/waf/latest/developerguide/waf-rule-statement-type-rate-based.html
    and its -request-limiting, -high-level-settings, -aggregation-options and
    -caveats pages
  - Creating and associating a web ACL:
    https://docs.aws.amazon.com/waf/latest/developerguide/web-acl-creating.html and
    https://docs.aws.amazon.com/waf/latest/developerguide/web-acl-associating-aws-resource.html
  - AWS Budgets: https://docs.aws.amazon.com/cost-management/latest/userguide/budgets-create.html,
    https://docs.aws.amazon.com/cost-management/latest/userguide/budgets-managing-costs.html
    and https://aws.amazon.com/aws-cost-management/aws-budgets/pricing/
- Copernicus DEM bucket regions:
  https://registry.opendata.aws/copernicus-dem/
