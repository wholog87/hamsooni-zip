#!/usr/bin/env bash
# Windows on ARM64 (aarch64-pc-windows-gnullvm) 크로스 빌드 — 시험 안 한 추가 결과물.
# 끝나면 dist/<판>/arm64/ 에 exe, relink-kit.zip, 7zip-source/…-src.zip, THIRD-PARTY-NOTICES.txt, TERMS.txt 가 함께 생김.
# 사전: rustup target add aarch64-pc-windows-gnullvm, build-windows.sh 와 같은 llvm-mingw(ucrt).
set -euo pipefail
cd "$(dirname "$0")"
# 밖의 CARGO_TARGET_DIR 이 있으면 cargo 는 그쪽으로 쓰고, 이 스크립트는 target/ 에서 복사해
# 낡은 exe 가 dist 로 나간다. 밖의 CARGO_FEATURE_STORE 도 판과 어긋날 수 있어 지운다.
# 판은 아래 HZ_EDITION(기본 portable) 만 본다.
unset CARGO_TARGET_DIR
unset CARGO_FEATURE_STORE
L="${LLVM_MINGW:-$HOME/tools/llvm-mingw-20261020-ucrt-ubuntu-22.04-x86_64}"
T=aarch64-pc-windows-gnullvm
TU=AARCH64_PC_WINDOWS_GNULLVM
Tu=aarch64_pc_windows_gnullvm
export PATH="$L/bin:$PATH"
SHIM="$HOME/tools/gccshim-arm64"
mkdir -p "$SHIM/inc"; for h in PowrProf Wbemidl; do [ -f "$SHIM/inc/$h.h" ] || echo "#include <$(echo $h | tr A-Z a-z).h>" > "$SHIM/inc/$h.h"; done
# 7-Zip/UnRAR 빌드 스크립트가 stdc++ 를 링크하라고 함 → llvm-mingw 의 libc++ 로
[ -s "$SHIM/libstdc++.a" ] || cp "$L/aarch64-w64-mingw32/lib/libc++.a" "$SHIM/libstdc++.a"
REMAP="--remap-path-prefix=$PWD=/hz --remap-path-prefix=$HOME/.cargo=/cargo --remap-path-prefix=$HOME/.rustup=/rustup --remap-path-prefix=$L=/llvm-mingw"
export "CC_$Tu=aarch64-w64-mingw32-clang" "CXX_$Tu=aarch64-w64-mingw32-clang++" "AR_$Tu=llvm-ar"
export "CFLAGS_$Tu=-ffile-prefix-map=$PWD=/hz -ffile-prefix-map=$HOME/.cargo=/cargo"
export "CXXFLAGS_$Tu=-I$SHIM/inc -march=armv8-a+crc+crypto -ffile-prefix-map=$PWD=/hz -ffile-prefix-map=$HOME/.cargo=/cargo"
export HZ_WINDRES=aarch64-w64-mingw32-windres
if [ -z "${HZ_COMMIT:-}" ]; then
  HZ_COMMIT="$(git rev-parse --short=10 HEAD 2>/dev/null || echo unknown)"
  if [ "$HZ_COMMIT" != unknown ] && [ -n "$(git status --porcelain --untracked-files=no 2>/dev/null)" ]; then HZ_COMMIT="$HZ_COMMIT-dirty"; fi
fi
export HZ_COMMIT
export HZ_BUILD="${HZ_BUILD:-$(git rev-list --count HEAD 2>/dev/null || echo 0)}"
RT="$(ls "$L"/lib/clang/*/lib/windows/libclang_rt.builtins-aarch64.a | head -1)"
# 판: HZ_EDITION=portable(기본, GitHub exe) 또는 store(Microsoft Store 꾸러미용). 결과는 dist/<판>/<x64|arm64>/ 에 따로 나온다
ED="${HZ_EDITION:-portable}"
case "$ED" in
  portable) FEAT=() ;;
  store) FEAT=(--features store) ;;
  *) echo "HZ_EDITION 은 portable 또는 store 여야 해요: $ED"; exit 1 ;;
esac
D="dist/$ED/arm64"
export HZ_DIST="$PWD/$D"
( cd shellext && env "CARGO_TARGET_${TU}_LINKER=aarch64-w64-mingw32-clang" RUSTFLAGS="$REMAP -C link-arg=-Wl,--no-insert-timestamp -C target-feature=+crt-static" cargo build --release --target $T --locked )
SHELLEXT_DLL="$PWD/shellext/target/$T/release/hz_shellext.dll"
if [ "$ED" = portable ]; then export HZ_SHELLEXT_DLL="$SHELLEXT_DLL"; else unset HZ_SHELLEXT_DLL; fi
mkdir -p "$D"
rm -rf "$D/relink-kit"; mkdir -p "$D/relink-kit"
export HZ_RELINK_KIT="$PWD/$D/relink-kit" HZ_REAL_LINKER="$L/bin/aarch64-w64-mingw32-clang"
APP_TARGET="$PWD/target"
CARGO_TARGET_DIR="$APP_TARGET" env "CARGO_TARGET_${TU}_LINKER=$PWD/tools/hz-link-wrap.sh" RUSTFLAGS="$REMAP -C link-arg=-Wl,--no-insert-timestamp -C link-arg=$RT -C target-feature=+crt-static -L $SHIM" cargo build --release --target $T ${FEAT[@]+"${FEAT[@]}"} "$@"
cp "$APP_TARGET/$T/release/hamsooni-zip.exe" "$D/hamsooni-zip-arm64.exe"
ls -l "$D/hamsooni-zip-arm64.exe"
if [ "$ED" = store ]; then cp "$SHELLEXT_DLL" "$D/hz-shellext.dll"; ls -l "$D/hz-shellext.dll"; fi
# x86_64 와 같게 (HZ_EDITION 은 build-windows.sh 와 같음) 키트 zip·7-Zip 대응 소스 zip·제3자 고지·이용 조건까지 한 번에 (업로드하지 않음)
[ -x "$D/relink-kit/link.sh" ] || { echo "arm64 relink-kit/link.sh 가 안 생겼어요"; exit 1; }
cp -a tools/relink-kit-README.md "$D/relink-kit/README.md"
python3 tools/pack-relink-kit.py "$D/relink-kit" "$D/relink-kit.zip"
"./tools/pack-dist-notices.sh"
./tools/check-dist.sh "$D/hamsooni-zip-arm64.exe" "$D"
if [ "$ED" = store ]; then python3 tools/store/make-store-msix.py --check-exe "$D/hamsooni-zip-arm64.exe"; fi
