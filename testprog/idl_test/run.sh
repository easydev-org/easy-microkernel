#!/usr/bin/env bash
# Host-side property/round-trip tests for IDL-generated codecs. Compiles the
# generated RPC modules against a pure `libeasyrt` shim (no syscalls / no_std) and
# fuzz-tests every struct/enum/method args codec + buffer for round-trip
# correctness. Runs as a normal `rustc --test`. Exit non-zero on failure.
set -eu
cd "$(dirname "$0")"
export PATH=/root/.cargo/bin:$PATH
WORK=/tmp/idl_proptest
mkdir -p "$WORK"

# Pure shim crate named `libeasyrt` (replaces the real one for host tests).
cp shim_libeasyrt.rs "$WORK/libeasyrt.rs"
rustc --edition 2021 --crate-type=rlib --crate-name libeasyrt -o "$WORK/libeasyrt.rlib" "$WORK/libeasyrt.rs"

IDLDIR="${USERLAND:-$PWD/../../easy-userland}/idl"
fail=0
for idl in "$IDLDIR"/*.idl; do
  [ -f "$idl" ] || continue
  base=$(basename "$idl" .idl)
  rpc="$WORK/${base}_rpc.rs"
  test="$WORK/${base}_test.rs"
  bin="$WORK/${base}_test"
  python3 "$IDLDIR/idlgen.py" "$idl" "$rpc" >/dev/null
  python3 idl_testgen.py "$idl" "$rpc" "$test" >/dev/null
  echo "=== $base ==="
  if rustc --edition 2021 --test --extern libeasyrt="$WORK/libeasyrt.rlib" -o "$bin" "$test" 2>"$WORK/err.log"; then
    if "$bin" 2>&1 | tail -3; then :; else echo "FAILED: $base"; fail=1; fi
  else
    echo "COMPILE FAILED: $base"; head -20 "$WORK/err.log"; fail=1
  fi
done
# Kernel capability-table property tests (pure logic from src/cap.rs).
echo "=== kernel cap-table ==="
if rustc --edition 2021 --test -o "$WORK/cap_props" cap_props.rs 2>"$WORK/err2.log"; then
  "$WORK/cap_props" 2>&1 | tail -3 || fail=1
else
  echo "COMPILE FAILED: cap_props"; cat "$WORK/err2.log"; fail=1
fi
if [ "$fail" = 0 ]; then echo "[idl_proptest] ALL PASS"; else echo "[idl_proptest] FAILURES"; exit 1; fi