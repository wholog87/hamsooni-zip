#!/usr/bin/env bash
# Rust 크레이트 라이선스·알려진 보안 취약점 검사 (cargo-deny, 두 윈도우 배포 타깃: x86_64-pc-windows-gnu + aarch64-pc-windows-gnullvm).
# 본 프로그램과 윈11 메뉴 DLL(shellext) 둘 다. 벤더 C/C++(7-Zip, UnRAR)·글꼴은 범위 밖 → THIRD-PARTY-NOTICES.txt 로 따로 확인.
# 사용: tools/license-check.sh   (HZ_SKIP_DENY=1 이면 건너뜀 — 공개 빌드에서는 쓰지 말 것)
# 라이선스는 오프라인, 취약점(advisories)은 자문 DB 를 받아 검사합니다(네트워크 필요). HZ_SKIP_ADVISORIES=1 이면 취약점만 건너뜀.
set -euo pipefail  # pipefail: tail 뒤에도 cargo-deny 실패가 남음
cd "$(dirname "$0")/.."
if [ "${HZ_SKIP_DENY:-0}" = 1 ]; then echo "license-check: 건너뜀 (HZ_SKIP_DENY=1)"; exit 0; fi
command -v cargo-deny >/dev/null || { echo "cargo-deny 가 없습니다: cargo install --locked cargo-deny"; exit 1; }
cargo deny --offline --manifest-path Cargo.toml --config deny.toml check licenses 2>&1 | tail -3
cargo deny --offline --manifest-path shellext/Cargo.toml --config deny.toml check licenses 2>&1 | tail -3
if [ "${HZ_SKIP_ADVISORIES:-0}" = 1 ]; then
  echo "advisories: 건너뜀 (HZ_SKIP_ADVISORIES=1)"
else
  cargo deny --manifest-path Cargo.toml --config deny.toml check advisories 2>&1 | tail -5
  cargo deny --manifest-path shellext/Cargo.toml --config deny.toml check advisories 2>&1 | tail -5
fi
echo "license-check OK (본 프로그램 + shellext, x86_64 + ARM64, licenses+advisories)"
