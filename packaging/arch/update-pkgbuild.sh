#!/usr/bin/env bash
# Usage: packaging/arch/update-pkgbuild.sh 2.1.0
# Downloads the GitHub tag tarball, and writes pkgver and its real sha256 into the PKGBUILD.
set -euo pipefail
ver="${1:?usage: $0 <x.y.z>}"
[[ "$ver" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "not a version: $ver" >&2; exit 2; }
dir="$(cd "$(dirname "$0")" && pwd)"
tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT
curl --fail --location --silent --show-error \
  "https://github.com/jswithpreston/Bystro/archive/refs/tags/v${ver}.tar.gz" -o "$tmp"
sum="$(sha256sum "$tmp" | cut -d' ' -f1)"
sed -i -E "s/^pkgver=.*/pkgver=${ver}/; s/^pkgrel=.*/pkgrel=1/; s/^sha256sums=.*/sha256sums=('${sum}')/" "$dir/PKGBUILD"
grep -E '^(pkgver|sha256sums)=' "$dir/PKGBUILD"
