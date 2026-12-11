#!/usr/bin/env bash
set -euo pipefail

# One-time AWS setup for the playground, as steps you run one at a time.
# It does by command line what web/SETUP.md sections 1 to 4 describe for the
# console. Nothing here has been run against AWS: read `plan` first.
#
#   tools/aws-setup.sh plan           print what each step would send; calls nothing
#   tools/aws-setup.sh whoami         which AWS account these credentials are (read-only)
#   tools/aws-setup.sh cert           1. request the certificate; prints the DNS record to add
#   tools/aws-setup.sh cert-status       ...until it says ISSUED (read-only)
#   tools/aws-setup.sh bucket         2. create the private bucket
#   tools/aws-setup.sh distribution   3. create the distribution, then let it read the bucket
#   tools/aws-setup.sh status            distribution state and the DNS record to add (read-only)
#
# Each step records what it made in deploy.env beside deploy.sh, which reads it.
# Steps refuse to run twice. The flat-rate plan and the rate rule are console
# work: see "Abuse and cost limits" in web/SETUP.md.

HOST="terrain2image.littleearth.ca"     # the playground hostname
BUCKET="terrain2image"                  # must be unused in all of S3; change if taken
REGION="ca-west-1"                      # the bucket's region (Skywatch's)
PRICE_CLASS="PriceClass_100"            # North America and Europe edges; PriceClass_All for everywhere

CACHING_OPTIMIZED="658327ea-f89d-4fab-a63d-7e88639e58f6"   # AWS managed cache policy
CACHING_UNCOMPRESSED="b2884449-e4de-46a7-ac36-70bc7f1ddd6d" # the same, compression off (tiles)

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ENV_FILE="$ROOT/deploy.env"
[[ -f "$ENV_FILE" ]] && source "$ENV_FILE"

remember() {  # remember NAME VALUE
  touch "$ENV_FILE"
  grep -v "^$1=" "$ENV_FILE" > "$ENV_FILE.tmp" || true
  echo "$1=\"$2\"" >> "$ENV_FILE.tmp"
  mv "$ENV_FILE.tmp" "$ENV_FILE"
  echo "  recorded $1=$2 in deploy.env"
}
need() { [[ -n "${!1:-}" ]] || { echo "✘ $1 is not in deploy.env yet: run the '$2' step first." >&2; exit 2; }; }
once() { [[ -z "${!1:-}" ]] || { echo "✘ $1 is already in deploy.env (${!1}): this step has been run." >&2; exit 2; }; }

oac_config() {
  cat <<JSON
{
  "Name": "$BUCKET-oac",
  "Description": "CloudFront reads the playground bucket",
  "SigningProtocol": "sigv4",
  "SigningBehavior": "always",
  "OriginAccessControlOriginType": "s3"
}
JSON
}

behaviour() {  # behaviour ORIGIN_ID CACHE_POLICY COMPRESS
  cat <<JSON
    "TargetOriginId": "$1",
    "ViewerProtocolPolicy": "redirect-to-https",
    "AllowedMethods": { "Quantity": 2, "Items": ["GET", "HEAD"],
      "CachedMethods": { "Quantity": 2, "Items": ["GET", "HEAD"] } },
    "Compress": $3,
    "CachePolicyId": "$2"
JSON
}

public_origin() {  # public_origin ID BUCKET_NAME
  cat <<JSON
      { "Id": "$1", "DomainName": "$2.s3.eu-central-1.amazonaws.com",
        "S3OriginConfig": { "OriginAccessIdentity": "" } }
JSON
}

distribution_config() {  # distribution_config OAC_ID CERT_ARN REFERENCE
  cat <<JSON
{
  "CallerReference": "$3",
  "Comment": "terrain2image playground",
  "Enabled": true,
  "DefaultRootObject": "index.html",
  "HttpVersion": "http2and3",
  "IsIPV6Enabled": true,
  "PriceClass": "$PRICE_CLASS",
  "Aliases": { "Quantity": 1, "Items": ["$HOST"] },
  "ViewerCertificate": {
    "ACMCertificateArn": "$2",
    "SSLSupportMethod": "sni-only",
    "MinimumProtocolVersion": "TLSv1.2_2021"
  },
  "Origins": {
    "Quantity": 3,
    "Items": [
      { "Id": "app", "DomainName": "$BUCKET.s3.$REGION.amazonaws.com",
        "OriginAccessControlId": "$1",
        "S3OriginConfig": { "OriginAccessIdentity": "" } },
$(public_origin cop90 copernicus-dem-90m),
$(public_origin cop30 copernicus-dem-30m)
    ]
  },
  "DefaultCacheBehavior": {
$(behaviour app "$CACHING_OPTIMIZED" true)
  },
  "CacheBehaviors": {
    "Quantity": 2,
    "Items": [
      { "PathPattern": "/Copernicus_DSM_COG_30_*",
$(behaviour cop90 "$CACHING_UNCOMPRESSED" false)
      },
      { "PathPattern": "/Copernicus_DSM_COG_10_*",
$(behaviour cop30 "$CACHING_UNCOMPRESSED" false)
      }
    ]
  }
}
JSON
}

bucket_policy() {  # bucket_policy DISTRIBUTION_ARN
  cat <<JSON
{
  "Version": "2012-10-17",
  "Statement": [{
    "Sid": "AllowCloudFrontRead",
    "Effect": "Allow",
    "Principal": { "Service": "cloudfront.amazonaws.com" },
    "Action": "s3:GetObject",
    "Resource": "arn:aws:s3:::$BUCKET/*",
    "Condition": { "StringEquals": { "AWS:SourceArn": "$1" } }
  }]
}
JSON
}

case "${1:-}" in
  plan)
    echo "Host $HOST, bucket $BUCKET in $REGION, $PRICE_CLASS."
    echo; echo "== cert: aws acm request-certificate --region us-east-1 --domain-name $HOST --validation-method DNS"
    echo; echo "== bucket: aws s3api create-bucket --bucket $BUCKET --region $REGION (location $REGION), then block all public access"
    echo; echo "== distribution: aws cloudfront create-origin-access-control with:"; oac_config
    echo; echo "   then aws cloudfront create-distribution with:"
    distribution_config "<OAC id>" "<certificate ARN>" "<reference>"
    echo; echo "   then aws s3api put-bucket-policy --bucket $BUCKET with:"; bucket_policy "<distribution ARN>"
    ;;

  whoami)
    aws sts get-caller-identity --query '{account: Account, arn: Arn}' --output table
    ;;

  cert)
    once CERT_ARN
    arn=$(aws acm request-certificate --region us-east-1 --domain-name "$HOST" \
      --validation-method DNS --query CertificateArn --output text)
    remember CERT_ARN "$arn"
    echo "  waiting a few seconds for the validation record…"; sleep 8
    "$0" cert-status
    ;;

  cert-status)
    need CERT_ARN cert
    aws acm describe-certificate --region us-east-1 --certificate-arn "$CERT_ARN" \
      --query 'Certificate.{status: Status, record_type: DomainValidationOptions[0].ResourceRecord.Type, record_name: DomainValidationOptions[0].ResourceRecord.Name, record_value: DomainValidationOptions[0].ResourceRecord.Value}' \
      --output table
    echo "  Until status is ISSUED: add that record at the DNS host exactly as shown, then run this again."
    ;;

  bucket)
    once BUCKET_MADE
    aws s3api create-bucket --bucket "$BUCKET" --region "$REGION" \
      --create-bucket-configuration "LocationConstraint=$REGION" > /dev/null
    aws s3api put-public-access-block --bucket "$BUCKET" --public-access-block-configuration \
      BlockPublicAcls=true,IgnorePublicAcls=true,BlockPublicPolicy=true,RestrictPublicBuckets=true
    remember BUCKET_MADE "$BUCKET"
    remember SITE_HOST_MADE "$HOST"
    ;;

  distribution)
    need CERT_ARN cert; need BUCKET_MADE bucket; once DISTRIBUTION_ID
    status=$(aws acm describe-certificate --region us-east-1 --certificate-arn "$CERT_ARN" --query Certificate.Status --output text)
    [[ "$status" == ISSUED ]] || { echo "✘ the certificate is $status, not ISSUED: CloudFront would refuse it." >&2; exit 2; }
    if [[ -z "${OAC_ID:-}" ]]; then
      OAC_ID=$(aws cloudfront create-origin-access-control --origin-access-control-config "$(oac_config)" \
        --query OriginAccessControl.Id --output text)
      remember OAC_ID "$OAC_ID"
    fi
    out=$(aws cloudfront create-distribution \
      --distribution-config "$(distribution_config "$OAC_ID" "$CERT_ARN" "playground-$(date +%s)")" \
      --query 'Distribution.[Id, ARN, DomainName]' --output text)
    read -r id arn domain <<< "$out"
    remember DISTRIBUTION_ID "$id"
    remember DISTRIBUTION_DOMAIN "$domain"
    aws s3api put-bucket-policy --bucket "$BUCKET" --policy "$(bucket_policy "$arn")"
    echo "  bucket policy set: only this distribution may read $BUCKET"
    echo
    echo "  Now add at the DNS host:  CNAME  $HOST  ->  $domain"
    ;;

  status)
    need DISTRIBUTION_ID distribution
    aws cloudfront get-distribution --id "$DISTRIBUTION_ID" \
      --query 'Distribution.{status: Status, domain: DomainName, aliases: DistributionConfig.Aliases.Items[0]}' --output table
    echo "  DNS record: CNAME  $HOST  ->  ${DISTRIBUTION_DOMAIN:-?}   (status Deployed means the edges have it)"
    ;;

  *) sed -n '4,17p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
