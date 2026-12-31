#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $EUID != 0 && $(uname -m) == x86_64 ]] || { echo 'Build as a normal user on Linux x86_64.' >&2; exit 1; }
export CARGO_TARGET_DIR="$PWD/target"
unset CARGO_ENCODED_RUSTFLAGS
export RUSTFLAGS="-C target-cpu=x86-64 --remap-path-prefix=$HOME=/build/user --remap-path-prefix=$PWD=/build/source"
export CXXFLAGS="-O2 -march=x86-64 -mtune=generic -fstack-protector-strong -D_FORTIFY_SOURCE=2 -ffile-prefix-map=$PWD=/build/source"
export CFLAGS="$CXXFLAGS"
if [[ -n ${XMG_CRT_DIR:-} ]]; then
    [[ -f $XMG_CRT_DIR/Scrt1.o ]] || exit 1
    export LDFLAGS="-B$XMG_CRT_DIR/ ${LDFLAGS:-}"
fi
jobs=${XMG_JOBS:-2}
case ${1:-all} in
  build|all)
    cargo build --release --locked -j "$jobs"
    cmake -S osd -B target/osd -DCMAKE_BUILD_TYPE=Release -DBUILD_TESTING=ON \
        -DCMAKE_EXE_LINKER_FLAGS:STRING="${LDFLAGS:-}"
    cmake --build target/osd --parallel "$jobs"
    ;;
  check) ;;
  *) exit 2 ;;
esac
if [[ ${1:-all} != build ]]; then
    # Keep desktop preferences and the user's update timer out of package tests.
    test_config=$(mktemp -d /tmp/xmg-test-config.XXXXXXXX)
    trap 'rm -rf -- "$test_config"' EXIT
    export XDG_CONFIG_HOME="$test_config"
    cargo test --release --locked -j "$jobs"
    for file in ui/*.js; do node --check "$file"; done
    for suite in tests/*.test.cjs; do node "$suite"; done
    python3 -B -m unittest discover -s src
    python3 -B -m unittest discover -s driver
    python3 -B -m unittest discover -s packaging
    python3 -B -m unittest discover -s benchmarks
    ctest --test-dir target/osd --output-on-failure
    desktop-file-validate ./*.desktop osd/*.desktop
    xmllint --noout --nonet driver/*.policy
    if udevadm verify --help >/dev/null 2>&1; then
        udevadm verify "$PWD/70-xmg-control-center-rgb.rules"
    fi
fi
