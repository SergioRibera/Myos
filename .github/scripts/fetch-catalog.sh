#!/usr/bin/env bash
# Put the newest published catalog this build reads (catalog.db + its signed
# manifest) into assets/catalog/ so the app bundles it. The manifest
# signature is checked against the app's public key and the file against the
# manifest; the app checks both again when it installs the bundled copy.
#
# A release must ship a catalog the app can read: the newest `catalog-v*`
# release whose catalog schema equals CATALOG_SCHEMA_VERSION of
# crates/store is taken; with none, the newest one whose schema is between
# CATALOG_MIN_SCHEMA_VERSION and CATALOG_SCHEMA_VERSION (the app reads those
# too, without what the newer schema added), so a release does not wait for
# a catalog of a just-raised schema (`catalog-pick.sh`). The moving
# `catalog` release may already carry a newer schema, or still an older
# one, so it is never taken. None found, or no key in the app: the build
# fails. Needs GH_TOKEN.
set -euo pipefail

dest=assets/catalog
repo=(--repo "$GITHUB_REPOSITORY")
pub=$(bash .github/scripts/catalog-sig.sh public-key)
if [ -z "$pub" ]; then
  echo "::error::PUBLIC_KEY unset in src/reference.rs: cannot vet the bundled catalog"
  exit 1
fi
schema=$(sed -n 's/^pub const CATALOG_SCHEMA_VERSION: u32 = \([0-9]*\);$/\1/p' crates/store/src/catalog.rs)
oldest=$(sed -n 's/^pub const CATALOG_MIN_SCHEMA_VERSION: u32 = \([0-9]*\);$/\1/p' crates/store/src/catalog.rs)
if [ -z "$schema" ] || [ -z "$oldest" ]; then
  echo "::error::CATALOG_SCHEMA_VERSION or CATALOG_MIN_SCHEMA_VERSION not found in crates/store/src/catalog.rs"
  exit 1
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# Newest version first (the tag carries it); catalogs are published weekly,
# so 60 covers about a year. Stops at the first catalog of the current schema.
: > "$tmp/schemas"
for tag in $(gh release list "${repo[@]}" --limit 200 --json tagName \
    --jq '[.[].tagName | select(test("^catalog-v[0-9]+$"))] | sort_by(ltrimstr("catalog-v") | tonumber) | reverse | .[:60][]'); do
  rm -f "$tmp/manifest" "$tmp/manifest.sig"
  gh release download "$tag" "${repo[@]}" --pattern manifest --pattern manifest.sig --dir "$tmp" --clobber
  # catalog <file> <schema> <version> <size> <sha>
  found_schema=$(awk '$1 == "catalog" { print $3 }' "$tmp/manifest")
  echo "$tag $found_schema" >> "$tmp/schemas"
  if [ "$found_schema" = "$schema" ]; then
    break
  fi
done
if ! found=$(bash .github/scripts/catalog-pick.sh "$schema" "$oldest" < "$tmp/schemas"); then
  echo "::error::no published catalog with schema $oldest to $schema: run the catalog workflow on this commit first"
  exit 1
fi
found_schema=$(awk -v t="$found" '$1 == t { print $2 }' "$tmp/schemas")
if [ "$found_schema" != "$schema" ]; then
  echo "::warning::no catalog of schema $schema yet: bundling $found (schema $found_schema, read without what schema $schema added)"
fi
echo "bundling $found (schema $found_schema)"
# The manifest left in $tmp may be a newer release's: fetch the chosen one's.
rm -f "$tmp/manifest" "$tmp/manifest.sig"
gh release download "$found" "${repo[@]}" --pattern catalog.db --pattern manifest --pattern manifest.sig --dir "$tmp" --clobber
bash .github/scripts/catalog-sig.sh verify "$tmp" "$pub"
cp "$tmp/catalog.db" "$tmp/manifest" "$tmp/manifest.sig" "$dest/"
# Flakes only see files git knows: stage the ignored downloads.
git add --force "$dest/catalog.db" "$dest/manifest" "$dest/manifest.sig"
