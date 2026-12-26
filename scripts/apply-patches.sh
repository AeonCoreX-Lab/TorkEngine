#!/bin/sh
# Apply the TorkEngine patch layer + branding asset overlay to upstream/.
set -eu
cd "$(dirname "$0")/.."
for p in patches/*.patch; do
  echo "applying $p"
  git -C upstream apply --check "../$p"
  git -C upstream apply "../$p"
done
cp branding/splash.png upstream/main/splash.png
cp branding/app_icon.png upstream/main/app_icon.png
echo "branding overlay applied"
grep -m1 '^name' upstream/version.py
