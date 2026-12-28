#!/usr/bin/env bash
# 배포 폴더(HZ_DIST, 없으면 dist)에 제3자 고지와 7-Zip 26.06 대응 소스를 넣는다. (업로드하지 않음)
set -euo pipefail
cd "$(dirname "$0")/.."
./tools/license-check.sh   # Rust 크레이트 라이선스 (cargo-deny, x86_64+ARM64, 본 프로그램+shellext)
python3 tools/gen-notices.py
python3 tools/pack-7zip-source.py
DIST="${HZ_DIST:-dist}"
mkdir -p "$DIST"
cp -a TERMS.txt "$DIST/TERMS.txt"
ls -l "$DIST/THIRD-PARTY-NOTICES.txt" "$DIST/TERMS.txt" "$DIST/7zip-source/"
