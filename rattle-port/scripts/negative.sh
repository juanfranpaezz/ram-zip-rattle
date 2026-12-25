#!/bin/bash
# Negative tests for the Rattle block store: each variant plants a bug and the build must be rejected.
# A control builds the unmodified store and must pass, so a rejection means the bug was caught,
# not that the build is broken for another reason.
#
#   RATTLE_TREE=/path/to/rattle-checkout ./scripts/negative.sh
#
# Expected: control exit=0, every neg_* exit=1. ctl_no_relink_proof is a diagnostic, see below.
set -u
here=$(cd "$(dirname "$0")/.." && pwd)
tree=${RATTLE_TREE:-$here/tree}/rattle
out=$here/results/negative
mkdir -p $out
fail=0
variant() {  # name, expected exit, description, then shell commands run inside the copied crate
  local name=$1 want=$2 desc=$3; shift 3
  rm -rf $tree/ramzip/$name
  cp -r $here/store $tree/ramzip/$name
  for cmd in "$@"; do (cd $tree/ramzip/$name && eval "$cmd"); done
  if [ $# -gt 0 ] && diff -qr $here/store $tree/ramzip/$name > /dev/null; then echo "$name: the edit changed nothing" >&2; exit 2; fi
  diff -ru $here/store $tree/ramzip/$name | sed "s|$here/store|store|; s|$tree/ramzip/$name|$name|" > $out/$name.diff
  (cd $tree && nice -n 10 bazel build //ramzip/$name:blockstore > $out/$name.log 2>&1)
  local code=$?
  local verdict=OK; [ "$code" = "$want" ] || { verdict=UNEXPECTED; fail=1; }
  echo "$name exit=$code expected=$want $verdict :: $desc"
  grep -E "^error|goal " $out/$name.log | grep -v "^ERROR" | head -4 | cut -c1-220
  sed -i "s|$tree|<RATTLE_TREE>/rattle|g; s|$here|<repo>/rattle-port|g; s|/home/[^ ]*/.cache|<cache>|g" $out/$name.log
  rm -rf $tree/ramzip/$name
}
# 0. Control: unmodified code must verify.
variant control 0 "unmodified store"
# 1. Refcount: take_ref adds 2. Caught by take_ref's own contract (bump), a local helper contract.
variant neg_refcount 1 "take_ref adds 2" "sed -i 's/\*at_mut(refs, m - 1) += 1;/*at_mut(refs, m - 1) += 2;/' src/lib.rt"
# 2. Copy-on-write: find_free returns a block WITH references. Caught by find_free's local contract.
variant neg_cow 1 "find_free looks for refs != 0" "sed -i 's/if \*at(refs, p) == 0 {/if *at(refs, p) != 0 {/' src/lib.rt"
# 3. read without its bounds precondition.
variant neg_bounds 1 "read without requires i < len" "sed -i '/pub fn read/,/ensures/{/requires { i < length self.now.slots }/d}' src/lib.rt"
# 4. Isolation: write also clears slot i+1. Caught by the high-level frame property of write (returns-clause-others).
variant neg_others 1 "write also clears slot i+1" "sed -i 's/        self.relink(i, p + 1);/        self.relink(i, p + 1); if i + 1 < self.slots.len() { self.relink(i + 1, 0); }/' src/lib.rt"
# 5. Leak: relink drops the reference of the NEW block instead of the old one. Proofs left untouched;
#    the hand proof of the refcount invariant no longer type-checks.
variant neg_leak_v2 1 "relink drops m instead of old" "sed -i 's/        drop_ref(&mut self.refs, old);/        drop_ref(\&mut self.refs, m);/' src/lib.rt"
# 6. Copy-on-write: alloc writes the value into physical block 0 instead of the free block q.
#    The hand proof of alloc (keeps) no longer type-checks.
variant neg_cow_v2 1 "alloc overwrites phys[0]" "sed -i 's/            \*at_mut(&mut self.phys, q) = v;/            *at_mut(\&mut self.phys, 0) = v;/' src/lib.rt"
# Diagnostic: the CORRECT code without the hand proofs of relink fails too (expected exit 1).
# This is why an earlier leak test that removed those proofs proved nothing, and was replaced by neg_leak_v2.
variant ctl_no_relink_proof 1 "correct code, relink hand proofs removed" "sed -i '/Relink/d' proofs/Lib.antt" "rm -f proofs/Relink.antt"
exit $fail
