#!/usr/bin/env bash
# 배포 폴더 확인: 실행 파일과 같은 빌드에서 다시 링크 키트·7-Zip 대응 소스·제3자 고지·이용 조건이 모두 나왔는지.
# 사용: tools/check-dist.sh dist/hamsooni-zip.exe dist   또는   tools/check-dist.sh dist/arm64/hamsooni-zip-arm64.exe dist/arm64
set -euo pipefail
exe=$1; d=$2; bad=0
need=("$d/relink-kit.zip" "$d/7zip-source/7zip-26.06-hamsooni-src.zip" "$d/THIRD-PARTY-NOTICES.txt" "$d/TERMS.txt")
[ -s "$exe" ] || { echo "MISSING $exe"; exit 1; }
# 도장: HZ_BUILD·HZ_COMMIT 이 exe 에 있고, 배포 폴더의 판(portable/store)과 같은지
ed=""
case "$d" in
  */portable|*/portable/*) ed=portable ;;
  */store|*/store/*) ed=store ;;
esac
if [ -z "$ed" ]; then echo "dist 경로에서 판(portable/store)을 알 수 없어요: $d"; bad=1
else python3 "$(dirname "$0")/check-exe-stamp.py" "$exe" "$ed" || bad=1
fi
for f in "${need[@]}"; do
  if [ ! -s "$f" ]; then echo "MISSING $f"; bad=1
  elif [ "$f" -ot "$exe" ] && [ "${f##*/}" = relink-kit.zip ]; then echo "STALE $f (exe 보다 오래됨)"; bad=1
  else echo "ok $f ($(stat -c %s "$f") bytes)"; fi
done
# 키트 안 README 가 hz_rng.h 를 적는지, 소스 zip 에 hz_rng.h 가 있는지
# (grep -q 는 일찍 끝나 unzip 이 SIGPIPE → pipefail 로 거짓 실패: 출력을 먼저 받음)
kit_readme=$(unzip -p "$d/relink-kit.zip" relink-kit/README.md 2>/dev/null || true)
src_list=$(unzip -l "$d/7zip-source/7zip-26.06-hamsooni-src.zip" 2>/dev/null || true)
grep -q hz_rng.h <<<"$kit_readme" || { echo "BAD relink-kit README: hz_rng.h 안내 없음"; bad=1; }
grep -q 'CPP/7zip/Hz/hz_rng.h' <<<"$src_list" || { echo "BAD 7-Zip 소스 zip 에 hz_rng.h 없음"; bad=1; }
cmp -s "$d/THIRD-PARTY-NOTICES.txt" THIRD-PARTY-NOTICES.txt || { echo "BAD 고지 파일이 저장소 것과 다름"; bad=1; }
# build-windows.sh → pack-dist-notices 가 고지를 다시 쓸 때 unRAR 제한 문단이 빠지지 않았는지
while IFS= read -r mark; do
  grep -F -q -- "$mark" "$d/THIRD-PARTY-NOTICES.txt" || { echo "BAD 고지에 unRAR 문단 없음: $mark"; bad=1; }
done <<'MARKS'
unRAR license restriction
The "GNU LGPL" with "unRAR license restriction"
----- unRAR 라이선스 — 7-Zip 26.06 동봉본 (vendor/7zip/DOC/unRarLicense.txt) -----
----- unRAR 라이선스 — UnRAR 7.23 안정판 소스 동봉본 (vendor/unrar_sys/vendor/unrar/license.txt) -----
cannot be used to re-create the RAR compression algorithm
The source code of unRAR utility is freeware
MARKS
# 실행 파일이 윈도우 기본 DLL 밖(MSVCP·VCRUNTIME·libc++ 등)을 import 하면 실패
python3 "$(dirname "$0")/check-exe-imports.py" "$exe" || bad=1
[ $bad = 0 ] && echo "dist OK: $d" || { echo "dist 불완전: $d"; exit 1; }
