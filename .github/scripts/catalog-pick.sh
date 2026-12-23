#!/usr/bin/env bash
# Picks the catalog release a build bundles.
#
#   catalog-pick.sh CURRENT OLDEST < lines
#
# Each stdin line is "<tag> <schema>", newest release first. Prints the
# newest tag whose schema is CURRENT; with none, the newest tag whose schema
# is between OLDEST and CURRENT (a build reads those too); with none,
# prints nothing and exits 1.
set -euo pipefail

current=${1:?current schema}
oldest=${2:?oldest schema}
fallback=
while read -r tag schema; do
  [ -n "$tag" ] || continue
  case "$schema" in
    '' | *[!0-9]*) continue ;;
  esac
  if [ "$schema" -eq "$current" ]; then
    echo "$tag"
    exit 0
  fi
  if [ -z "$fallback" ] && [ "$schema" -ge "$oldest" ] && [ "$schema" -lt "$current" ]; then
    fallback=$tag
  fi
done
if [ -n "$fallback" ]; then
  echo "$fallback"
  exit 0
fi
exit 1
