#!/usr/bin/env bash
# Linux 박스에서 Windows(x86_64, GNU/UCRT) 단일 exe 크로스 빌드.
# 사전: rustup target add x86_64-pc-windows-gnu, llvm-mingw(ucrt)를 ~/tools 에 풀어 둔 상태 (mingw-w64 apt 패키지는 이 박스에 없음)
set -euo pipefail
cd "$(dirname "$0")"
# 밖의 CARGO_TARGET_DIR 이 있으면 cargo 는 그쪽으로 쓰고, 이 스크립트는 target/ 에서 복사해
# 낡은 exe 가 dist 로 나간다. 밖의 CARGO_FEATURE_STORE 도 판과 어긋날 수 있어 지운다.
# 판은 아래 HZ_EDITION(기본 portable) 만 본다.
unset CARGO_TARGET_DIR
unset CARGO_FEATURE_STORE
L="${LLVM_MINGW:-$HOME/tools/llvm-mingw-20261020-ucrt-ubuntu-22.04-x86_64}"
SHIM="$HOME/tools/gccshim"   # llvm-mingw 에는 libgcc/libgcc_eh 가 없어 shim 필요
mkdir -p "$SHIM"; [ -f "$SHIM/libgcc.a" ] || "$L/bin/llvm-ar" rc "$SHIM/libgcc.a"
[ -f "$SHIM/libgcc_eh.a" ] || cp "$L/x86_64-w64-mingw32/lib/libunwind.a" "$SHIM/libgcc_eh.a"
export PATH="$L/bin:$PATH"
# unrar(C++) 용: llvm-mingw 에는 libstdc++ 가 없고 libc++ 만 있음 -> 같은 이름의 링커 스크립트 shim 으로 연결
export CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc AR_x86_64_pc_windows_gnu=llvm-ar CXX_x86_64_pc_windows_gnu=x86_64-w64-mingw32-clang++
# unrar 소스가 'PowrProf.h' 로 대소문자를 섞어 씀 -> 대소문자 구분 파일시스템용 포워딩 헤더
mkdir -p "$SHIM/inc"; for h in PowrProf Wbemidl; do [ -f "$SHIM/inc/$h.h" ] || echo "#include <$(echo $h | tr A-Z a-z).h>" > "$SHIM/inc/$h.h"; done
export CXXFLAGS_x86_64_pc_windows_gnu="-I$SHIM/inc"
[ -s "$SHIM/libstdc++.a" ] && [ "$(stat -c %s "$SHIM/libstdc++.a")" -gt 1000 ] || cp "$L/x86_64-w64-mingw32/lib/libc++.a" "$SHIM/libstdc++.a"
# 정적 CRT (+ 위 shim 경로). RUSTFLAGS 가 .cargo/config.toml 의 rustflags 를 덮어쓰므로 crt-static 도 여기서 지정
# 판: HZ_EDITION=portable(기본, GitHub exe) 또는 store(Microsoft Store 꾸러미용). 결과는 dist/<판>/<x64|arm64>/ 에 따로 나온다
ED="${HZ_EDITION:-portable}"
case "$ED" in
  portable) FEAT=() ;;
  store) FEAT=(--features store) ;;
  *) echo "HZ_EDITION 은 portable 또는 store 여야 해요: $ED"; exit 1 ;;
esac
D="dist/$ED/x64"
export HZ_DIST="$PWD/$D"
# 최종 exe 링크 입력을 $D/relink-kit 에 모아 LGPL 다시 링크에 쓴다
rm -rf "$D/relink-kit"
mkdir -p "$D/relink-kit"
export HZ_RELINK_KIT="$PWD/$D/relink-kit"
export HZ_REAL_LINKER="${HZ_REAL_LINKER:-$L/bin/x86_64-w64-mingw32-gcc}"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="$PWD/tools/hz-link-wrap.sh"
# UnRAR 은 __builtin_cpu_supports(__cpu_model) 를 씀 -> clang 내장 런타임(builtins) 을 함께 링크 (Rust 는 -nodefaultlibs)
RT="$(ls "$L"/lib/clang/*/lib/windows/libclang_rt.builtins-x86_64.a | head -1)"
# 재현 빌드: 빌드한 PC 의 경로가 exe 에 남지 않게 (패닉 위치 등) → 어느 폴더에서 빌드해도 같은 바이트
REMAP="--remap-path-prefix=$PWD=/hz --remap-path-prefix=$HOME/.cargo=/cargo --remap-path-prefix=$HOME/.rustup=/rustup --remap-path-prefix=$L=/llvm-mingw"
export CFLAGS_x86_64_pc_windows_gnu="-ffile-prefix-map=$PWD=/hz -ffile-prefix-map=$HOME/.cargo=/cargo"
export CXXFLAGS_x86_64_pc_windows_gnu="$CXXFLAGS_x86_64_pc_windows_gnu -ffile-prefix-map=$PWD=/hz -ffile-prefix-map=$HOME/.cargo=/cargo"
# 밖에서 주지 않았으면 HEAD 앞 10자리, 고친 채(추적 파일 변경) 빌드하면 -dirty 를 붙임 (예전엔 이 줄이 build.rs 의 -dirty 표시를 막았음)
if [ -z "${HZ_COMMIT:-}" ]; then
  HZ_COMMIT="$(git rev-parse --short=10 HEAD 2>/dev/null || echo unknown)"
  if [ "$HZ_COMMIT" != unknown ] && [ -n "$(git status --porcelain --untracked-files=no 2>/dev/null)" ]; then HZ_COMMIT="$HZ_COMMIT-dirty"; fi
fi
export HZ_COMMIT
export HZ_BUILD="${HZ_BUILD:-$(git rev-list --count HEAD 2>/dev/null || echo 0)}"
# 윈도우 11 새 오른쪽 클릭 메뉴 DLL: 포터블판은 exe 안에 넣고 (build.rs 가 HZ_SHELLEXT_DLL 을 읽음), 스토어판은 exe 에 넣지 않고
# 꾸러미 옆에 hz-shellext.dll 로 둔다 (꾸러미 매니페스트가 선언하고 스토어가 서명)
( cd shellext && CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-clang RUSTFLAGS="$REMAP -C link-arg=-Wl,--no-insert-timestamp -C target-feature=+crt-static -L $SHIM" cargo build --release --target x86_64-pc-windows-gnu --locked )
SHELLEXT_DLL="$PWD/shellext/target/x86_64-pc-windows-gnu/release/hz_shellext.dll"
if [ "$ED" = portable ]; then export HZ_SHELLEXT_DLL="$SHELLEXT_DLL"; else unset HZ_SHELLEXT_DLL; fi
# KnownDLLs 밖 DLL 은 미리 읽지 않음 → main 맨 앞 SetDefaultDllDirectories(System32) 뒤에 읽혀 exe 옆 가짜 DLL 을 안 씀 (platform::DELAY_LOADED_DLLS 와 같게)
DELAY=""; for d in dwmapi.dll uxtheme.dll opengl32.dll uiautomationcore.dll bcrypt.dll bcryptprimitives.dll; do DELAY="$DELAY -C link-arg=-Wl,--delayload=$d"; done; DELAY="$DELAY -C link-arg=-Wl,--dependent-load-flag=0x800"
APP_TARGET="$PWD/target"
CARGO_TARGET_DIR="$APP_TARGET" RUSTFLAGS="$REMAP -C link-arg=-Wl,--no-insert-timestamp -C link-arg=$RT $DELAY -C linker=$PWD/tools/hz-link-wrap.sh -C linker-flavor=gcc -C target-feature=+crt-static -L $SHIM" cargo build --release --target x86_64-pc-windows-gnu ${FEAT[@]+"${FEAT[@]}"} "$@"
mkdir -p "$D"
cp "$APP_TARGET/x86_64-pc-windows-gnu/release/hamsooni-zip.exe" "$D/hamsooni-zip.exe"
ls -l "$D/hamsooni-zip.exe"
if [ "$ED" = store ]; then cp "$SHELLEXT_DLL" "$D/hz-shellext.dll"; ls -l "$D/hz-shellext.dll"; fi
# 키트를 못 만들면 실패 (예전에는 말없이 건너뜀) — exe·키트·소스·고지는 한 번에 같이 나와야 함
[ -x "$D/relink-kit/link.sh" ] || { echo "relink-kit/link.sh 가 안 생겼어요 (링크 감싸개 확인)"; exit 1; }
cp -a tools/relink-kit-README.md "$D/relink-kit/README.md"
python3 tools/pack-relink-kit.py "$D/relink-kit" "$D/relink-kit.zip"

# 실행 파일 옆에 제3자 고지와 7-Zip 대응 소스를 둔다 (업로드하지 않음)
"./tools/pack-dist-notices.sh"
./tools/check-dist.sh "$D/hamsooni-zip.exe" "$D"
# 스토어판은 꾸러미를 만들기 전에 포터블 전용 글이 없는지 따로 확인
if [ "$ED" = store ]; then python3 tools/store/make-store-msix.py --check-exe "$D/hamsooni-zip.exe"; fi
