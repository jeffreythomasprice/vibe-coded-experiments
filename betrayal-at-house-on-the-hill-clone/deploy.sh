#!/usr/bin/env bash
# Deploys the game to https://betrayal.jeffrey.lol: applies terraform/, builds a release with
# Trunk, uploads dist/ to the S3 bucket and invalidates CloudFront. See README.md ("Deploy").
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")"

export AWS_PROFILE="${AWS_PROFILE:-personal}"
export AWS_REGION="${AWS_REGION:-us-east-1}"

# Applies whatever is in terraform/ first, so infrastructure changes never need a separately
# remembered `terraform apply`. A no-op plan just prints "No changes" without prompting.
terraform -chdir=terraform init
terraform -chdir=terraform apply

bucket="$(terraform -chdir=terraform output -raw bucket)"
distribution_id="$(terraform -chdir=terraform output -raw distribution_id)"

trunk build --release

# Hashed files (the js and wasm Trunk names by content) never change under one name.
aws s3 sync dist/ "s3://${bucket}/" \
  --delete \
  --exclude index.html \
  --exclude 'atlas/*' \
  --cache-control "public,max-age=31536000,immutable"

for wasm in dist/*.wasm; do
  aws s3 cp "$wasm" "s3://${bucket}/$(basename "$wasm")" \
    --content-type application/wasm \
    --cache-control "public,max-age=31536000,immutable"
done

# The atlases keep their names from build to build (boot.json, main-0.png, ...), so they must be
# revalidated rather than cached forever.
aws s3 sync dist/atlas/ "s3://${bucket}/atlas/" \
  --delete \
  --cache-control "no-cache"

aws s3 cp dist/index.html "s3://${bucket}/index.html" \
  --content-type "text/html; charset=utf-8" \
  --cache-control "no-cache"

aws cloudfront create-invalidation \
  --distribution-id "$distribution_id" \
  --paths '/*'

echo "deploy.sh: deployed to $(terraform -chdir=terraform output -raw site_url)"
