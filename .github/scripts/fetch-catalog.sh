#!/usr/bin/env bash
# Put the newest published catalog this build reads (catalog.db + its signed
# manifest) into assets/catalog/ so the app bundles it. The manifest
# signature is checked against the app's public key and the file against the
# manifest; the app checks both again when it installs the bundled copy.
#
# A release must ship a catalog the app can read: the newest `catalog-v*`
# release whose catalog schema equals CATALOG_SCHEMA_VERSION of
# crates/store is taken (the moving `catalog` release may already carry a
# newer schema, or still an older one). None found, or no key in the app:
# the build fails. Needs GH_TOKEN.
set -euo pipefail

dest=assets/catalog
repo=(--repo "$GITHUB_REPOSITORY")
pub=$(bash .github/scripts/catalog-sig.sh public-key)
if [ -z "$pub" ]; then
  echo "::error::PUBLIC_KEY unset in src/reference.rs: cannot vet the bundled catalog"
  exit 1
fi
schema=$(sed -n 's/^pub const CATALOG_SCHEMA_VERSION: u32 = \([0-9]*\);$/\1/p' crates/store/src/catalog.rs)
if [ -z "$schema" ]; then
  echo "::error::CATALOG_SCHEMA_VERSION not found in crates/store/src/catalog.rs"
  exit 1
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
found=
# Newest version first (the tag carries it); catalogs are published weekly,
# so 60 covers about a year.
for tag in $(gh release list "${repo[@]}" --limit 200 --json tagName \
    --jq '[.[].tagName | select(test("^catalog-v[0-9]+$"))] | sort_by(ltrimstr("catalog-v") | tonumber) | reverse | .[:60][]'); do
  rm -f "$tmp/manifest" "$tmp/manifest.sig"
  gh release download "$tag" "${repo[@]}" --pattern manifest --pattern manifest.sig --dir "$tmp" --clobber
  # catalog <file> <schema> <version> <size> <sha>
  if [ "$(awk '$1 == "catalog" { print $3 }' "$tmp/manifest")" = "$schema" ]; then
    found=$tag
    break
  fi
done
if [ -z "$found" ]; then
  echo "::error::no published catalog with schema $schema: run the catalog workflow on this commit first"
  exit 1
fi
echo "bundling $found (schema $schema)"
gh release download "$found" "${repo[@]}" --pattern catalog.db --dir "$tmp" --clobber
bash .github/scripts/catalog-sig.sh verify "$tmp" "$pub"
cp "$tmp/catalog.db" "$tmp/manifest" "$tmp/manifest.sig" "$dest/"
# Flakes only see files git knows: stage the ignored downloads.
git add --force "$dest/catalog.db" "$dest/manifest" "$dest/manifest.sig"
