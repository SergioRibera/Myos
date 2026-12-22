Bundled reference catalog: `catalog.db`, its `manifest` and `manifest.sig`.
Not committed.

- Release builds: `.github/scripts/fetch-catalog.sh` puts here the newest
  catalog published by the `catalog` workflow whose schema this build
  reads, after checking its signature and SHA-256. No such catalog fails
  the release.
- Development: `just catalog` builds one from the pinned sources with an
  unsigned manifest, which only debug builds accept.

On start the app installs the bundled copy when its manifest verifies, the
file matches it and it is newer than the installed one; later versions
arrive through the signed update channel (`src/reference.rs`).

Contents: exercises from free-exercise-db (Unlicense) with their muscles
and step-by-step instructions (Spanish steps of the most common lifts
written by hand, `tools/catalog-build/translations/steps-es.tsv`); foods
from USDA FoodData Central (CC0). free-exercise-db's images are never
included: they are not licensed for this use. Schema 4 added the steps;
the app still reads schema 3 files (no steps). Details:
`docs/db/schema.md` §6 and §10.
