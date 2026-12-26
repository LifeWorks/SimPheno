#!/bin/bash
# Build a kappy wheel (pyproject.toml, hatch_build.py; Phase 14 of
# docs/rust-rewrite/PLAN.md, rust/README.md "kappy").
#
#   dev/kappy/build-wheel.sh [--target TRIPLE] [--bin-dir DIR] [--out DIR]
#                            [--glibc X.Y] [--plat TAG] [--no-repair] [--pure]
#
# Default: builds the four agents kappy runs (KappaSwitchman, KaMoHa,
# KaSimAgent, KaSaAgent; no KappaSwitchman for Windows) with cargo's
# `dist` profile for TRIPLE (default: the host), then a platform wheel
# kappy-V-py3-none-PLAT.whl with them in kappy/bin/. On Linux the wheel is
# then given the manylinux tag its binaries allow (auditwheel repair; it
# must be installed with patchelf, e.g. `pip install auditwheel patchelf`).
#
#   --target TRIPLE  Rust target triple (cargo --target; sets the platform tag)
#   --bin-dir DIR    take the binaries from DIR instead of building them
#                    (e.g. rust/target/TRIPLE/dist of the release workflow)
#   --out DIR        where the wheel goes (default build/wheels, ignored by git)
#   --glibc X.Y      Linux: build against glibc X.Y with cargo-zigbuild (e.g.
#                    2.17 -> a manylinux2014 wheel; `pip install ziglang
#                    cargo-zigbuild`) instead of the host's glibc
#   --plat TAG       wheel platform tag instead of the derived one (no repair)
#   --no-repair      keep the linux_ARCH tag (no auditwheel)
#   --pure           the Python code only: kappy-V-py3-none-any.whl
#
# PYTHON (default python3, or python if there is no python3) runs pip.
# KAPPA_VERSION (e.g. the tag v4.1.3) sets both the binaries' --version and
# the wheel version (4.1.3); see hatch_build.py for the other sources.
# Prints the path of the wheel on its last line.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
TARGET=; BIN_DIR=; OUT=$ROOT/build/wheels; PLAT=; REPAIR=1; PURE=; GLIBC=
while [ $# -gt 0 ]; do
  case $1 in
    --target) TARGET=$2; shift 2 ;;
    --bin-dir) BIN_DIR=$2; shift 2 ;;
    --out) OUT=$2; shift 2 ;;
    --glibc) GLIBC=$2; shift 2 ;;
    --plat) PLAT=$2; REPAIR=; shift 2 ;;
    --no-repair) REPAIR=; shift ;;
    --pure) PURE=1; shift ;;
    -h|--help) sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//'; exit 0 ;;
    *) echo "build-wheel.sh: unknown option $1" >&2; exit 2 ;;
  esac
done
if [ -z "${PYTHON:-}" ]; then
  if command -v python3 > /dev/null; then PYTHON=python3; else PYTHON=python; fi
fi
mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd)
STAGE=$(mktemp -d "${TMPDIR:-/tmp}/kappy-wheel-XXXXXX")
trap 'rm -r "$STAGE"' EXIT

if [ -n "$PURE" ]; then
  env -u KAPPY_BIN_DIR -u KAPPY_TARGET -u KAPPY_WHEEL_PLAT \
    "$PYTHON" -m pip wheel --no-deps --no-cache-dir -w "$STAGE" "$ROOT" >&2
else
  if [ -z "$TARGET" ]; then
    TARGET=$(rustc -vV | sed -n 's/^host: //p')
  fi
  case $TARGET in
    *-windows-*) EXE=.exe; BINS="KaMoHa KaSimAgent KaSaAgent" ;;
    *) EXE=; BINS="KappaSwitchman KaMoHa KaSimAgent KaSaAgent" ;;
  esac
  if [ -z "$BIN_DIR" ]; then
    args=(); for b in $BINS; do args+=(--bin "$b"); done
    if [ -n "$GLIBC" ]; then
      case $TARGET in *-linux-gnu) ;; *) echo "build-wheel.sh: --glibc needs a *-linux-gnu target" >&2; exit 2 ;; esac
      # pip installs cargo-zigbuild and zig next to PYTHON
      scripts=$("$PYTHON" -c 'import sysconfig; print(sysconfig.get_path("scripts"))')
      (cd "$ROOT/rust" && PATH=$scripts:$PATH cargo zigbuild --profile dist --locked --target "$TARGET.$GLIBC" "${args[@]}") >&2
    else
      (cd "$ROOT/rust" && cargo build --profile dist --locked --target "$TARGET" "${args[@]}") >&2
    fi
    BIN_DIR=$ROOT/rust/target/$TARGET/dist
  fi
  BIN_DIR=$(cd "$BIN_DIR" && pwd)
  # Git Bash on Windows: hand the native Python a C:/... path
  if command -v cygpath > /dev/null; then BIN_DIR=$(cygpath -m "$BIN_DIR"); fi
  for b in $BINS; do
    [ -f "$BIN_DIR/$b$EXE" ] || { echo "build-wheel.sh: $BIN_DIR/$b$EXE is missing" >&2; exit 1; }
  done
  KAPPY_BIN_DIR=$BIN_DIR KAPPY_TARGET=$TARGET KAPPY_WHEEL_PLAT=$PLAT \
    "$PYTHON" -m pip wheel --no-deps --no-cache-dir -w "$STAGE" "$ROOT" >&2
fi

shopt -s nullglob
built=("$STAGE"/kappy-*.whl)
[ ${#built[@]} -eq 1 ] || { echo "build-wheel.sh: expected one wheel, got: ${built[*]:-none}" >&2; exit 1; }
whl=${built[0]}
case $(basename "$whl") in
  *-linux_*.whl)
    if [ -n "$REPAIR" ]; then
      # auditwheel picks the most compatible manylinux tag the binaries
      # satisfy (their newest GLIBC_x.y symbol version) and only retags:
      # the agents need nothing beyond libc, libm and libgcc_s
      mkdir "$STAGE/repaired"
      # auditwheel runs patchelf from PATH: pip installs it next to PYTHON
      scripts=$("$PYTHON" -c 'import sysconfig; print(sysconfig.get_path("scripts"))')
      PATH=$scripts:$PATH "$PYTHON" -m auditwheel repair -w "$STAGE/repaired" "$whl" >&2
      rep=("$STAGE"/repaired/kappy-*.whl)
      [ ${#rep[@]} -eq 1 ] || { echo "build-wheel.sh: auditwheel produced no wheel" >&2; exit 1; }
      whl=${rep[0]}
    fi ;;
esac
dest=$OUT/$(basename "$whl")
mv -f "$whl" "$dest"
echo "$dest"
