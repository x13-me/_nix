#!/usr/bin/env bash
# Reproducible build of the stateless decision translator.
#
# Outputs (under OUT, default bin, git-ignored):
#   decide                      the translator (Bend CLI policy + Rust core)
#   decide.c                    the emitted C, kept for inspection
#   libtranslator.a            the Rust static library the binary links
#
# Environment:
#   OUT          output directory (default: bin)
#   TESTS        1 (default) also builds the end-to-end policy driver
#   BEND         bend 2.0.41 compiler; default: command -v bend
#   CARGO        cargo for the Rust static library; default: command -v cargo
#   RUSTC        rustc cargo should drive; default: command -v rustc
#   CLANGWRAP    clang wrapper: a bin directory or the clang binary itself;
#                default: command -v clang
#   RUSTLIB      prebuilt libtranslator.a; when set, cargo is not invoked
#                (the Nix build supplies the library from its own cargo
#                derivation, which has the vendored, hash-verified deps)
#
# Tool paths arrive only through these variables or PATH; this script never
# hardcodes a versioned store path.
set -euo pipefail
cd "$(dirname "$0")"

BEND=${BEND:-$(command -v bend || true)}
CARGO=${CARGO:-$(command -v cargo || true)}
RUSTC=${RUSTC:-$(command -v rustc || true)}
SRC=src
OUT=${OUT:-bin}
TESTS=${TESTS:-1}
mkdir -p "$OUT"

if [ -z "$BEND" ]; then
  echo "build.sh: no bend on PATH; set BEND=<bend 2.0.41>" >&2
  exit 1
fi
if [ -z "${RUSTLIB:-}" ] && [ -z "$CARGO" ]; then
  echo "build.sh: no cargo on PATH; set CARGO=<cargo> or RUSTLIB=<libtranslator.a>" >&2
  exit 1
fi

if [ -n "${CLANGWRAP:-}" ]; then
  if [ -x "$CLANGWRAP/clang" ]; then
    export PATH="$CLANGWRAP:$PATH"
    CC="$CLANGWRAP/clang"
  elif [ -x "$CLANGWRAP" ]; then
    CC="$CLANGWRAP"
  else
    echo "build.sh: CLANGWRAP is neither a bin directory nor a clang binary: $CLANGWRAP" >&2
    exit 1
  fi
else
  CC=$(command -v clang || true)
  if [ -z "$CC" ]; then
    echo "build.sh: no clang on PATH; set CLANGWRAP=<clang bin dir or binary>" >&2
    exit 1
  fi
fi

# The Rust static library: prebuilt (Nix) or built here (local).
if [ -n "${RUSTLIB:-}" ]; then
  if [ "$(readlink -f "$RUSTLIB")" != "$(readlink -f "$OUT/libtranslator.a")" ]; then
    cp "$RUSTLIB" "$OUT/libtranslator.a"
  fi
  echo "linked in $OUT/libtranslator.a (prebuilt)"
else
  if [ -n "$RUSTC" ]; then
    export RUSTC
  fi
  (cd "$SRC/rust" && "$CARGO" build --release)
  cp "$SRC/rust/target/release/libtranslator.a" "$OUT/libtranslator.a"
  echo "built $OUT/libtranslator.a"
fi

# The end-to-end policy driver (test-only binary; runs the built
# decide against local mock upstreams).
if [ "$TESTS" = "1" ]; then
  if [ -z "$RUSTC" ]; then
    RUSTC=$(command -v rustc || true)
  fi
  if [ -z "$RUSTC" ]; then
    echo "build.sh: TESTS=1 needs rustc; set RUSTC=<rustc>" >&2
    exit 1
  fi
  "$RUSTC" --edition 2021 -O tests/driver.rs -o "$OUT/policy-driver"
  echo "built $OUT/policy-driver (end-to-end policy driver)"
fi

"$BEND" "$SRC/main.bend" -o "$OUT/decide.c"
echo "emitted $OUT/decide.c"

"$CC" -std=c11 -O3 "$OUT/decide.c" "$OUT/libtranslator.a" \
  -lpthread -lm -o "$OUT/decide"
echo "linked $OUT/decide"

ls -l "$OUT"
