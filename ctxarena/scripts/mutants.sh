#!/bin/bash
# Mutation check for the ctxarena fuzz test: plant 4 bugs, one at a time, in a temporary copy of the crate,
# and check that tests/fuzz.rs fails for each; then run the unmodified code as a control, which must pass.
#   ./scripts/mutants.sh        (from ctxarena/; logs in results/mutants/)
set -u
here=$(cd "$(dirname "$0")/.." && pwd)
out=$here/results/mutants; mkdir -p $out
work=$(mktemp -d); trap 'rm -rf $work' EXIT
mkdir -p $work/c && (cd $here && tar cf - --exclude=./target --exclude=./results . ) | (cd $work/c && tar xf -)
export CARGO_TARGET_DIR=$work/target
fail=0
run() { name=$1 want=$2 expr=$3
  cp $here/src/lib.rs $work/c/src/lib.rs
  if [ -n "$expr" ]; then
    sed -i "$expr" $work/c/src/lib.rs
    if cmp -s $here/src/lib.rs $work/c/src/lib.rs; then echo "$name: the sed changed nothing"; fail=1; return; fi
  fi
  (cd $work/c && FUZZ_SEEDS=5 timeout 900 nice -n 10 cargo test --release -j2 --test fuzz > $out/$name.log 2>&1); code=$?
  [ $code -ne 0 ] && code=1
  sed -i "s|$work/c|<ctxarena>|g; s|$work|<tmp>|g" $out/$name.log
  verdict=OK; [ "$code" = "$want" ] || { verdict=UNEXPECTED; fail=1; }
  echo "$name exit=$code expected=$want $verdict :: $(grep -m1 -E "panicked|assertion|invariant|leak|refcount" $out/$name.log | cut -c1-160)"
}
run control 0 ''
run m1_fork_without_incref 1 's/for &id in &s.ids { self.st.incref(id); }//'
run m2_edit_without_release 1 's/s.ids\[k\] = new; self.st.release(old);/s.ids[k] = new;/'
run m3_release_keeps_index_entry 1 's/if self.dedup \&\& self.index.get(\&h) == Some(\&id) { self.index.remove(\&h); }//'
run m4_truncate_off_by_one 1 's/keep.truncate(new_len - start);/keep.truncate(new_len - start - 1);/'
exit $fail
