#!/bin/bash
# Copies store/ and bench/ into a Rattle checkout and runs bazel there with nice 10.
#
#   RATTLE_TREE=/path/to/rattle ./sync.sh build //ramzip/store:blockstore
#
# RATTLE_TREE: the Rattle repository root (the folder that contains rattle/, antt/, x86-model/),
#              checked out at commit 3237c149 and bootstrapped so that rattle/build/rattle exists.
#              Default: ./tree next to this script (not included in this repository).
# BAZEL:       bazel binary (default: bazel from PATH, or bazelisk installed as bazel).
set -u
here=$(cd "$(dirname "$0")" && pwd)
tree=${RATTLE_TREE:-$here/tree}
if [ ! -d "$tree/rattle" ] || [ ! -x "$tree/rattle/build/rattle" ]; then
  echo "sync.sh: RATTLE_TREE=$tree is not a bootstrapped Rattle checkout (need rattle/ and rattle/build/rattle)." >&2
  echo "See rattle-port/README.md, section 'Get the Rattle compiler'." >&2
  exit 2
fi
BAZEL=${BAZEL:-bazel}
for c in store bench; do
  [ -d "$here/$c" ] || continue
  rm -rf "$tree/rattle/ramzip/$c"
  mkdir -p "$tree/rattle/ramzip"
  cp -r "$here/$c" "$tree/rattle/ramzip/$c"
done
cd "$tree/rattle"
nice -n 10 "$BAZEL" "$@"
