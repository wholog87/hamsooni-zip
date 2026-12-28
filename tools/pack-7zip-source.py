#!/usr/bin/env python3
"""vendor/7zip 을 dist/7zip-source/7zip-26.06-hamsooni-src.zip 으로 묶고 고지 파일을 복사한다."""
from __future__ import annotations

import os
import shutil
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RELINK = """햄순이zip — 7-Zip 26.06 소스와 다시 링크하는 방법
================================================

이 폴더는 햄순이zip 이 정적 링크한 7-Zip 엔진의 대응 소스입니다.

구성
- 공식 7-Zip 26.06 소스 (Igor Pavlov, GNU LGPL 2.1 이상, 일부 BSD, RAR 파일은 unRAR 제한)
- 햄순이가 추가한 읽기 전용 연결 파일만:
    CPP/7zip/Hz/hz7.cpp
    CPP/7zip/Hz/hz7.h
    CPP/7zip/Hz/hz_rng.h  (2026-11-17, 윈도우 빌드에서 강제 포함: RtlGenRandom 을 프로그램의 hz_RtlGenRandom
                          (BCryptGenRandom) 으로 바꿔 exe 옆 가짜 cryptbase.dll 이 읽히지 않게 함. 7-Zip 소스 자체는 그대로)
  연결부 추가일: 2026-10-30.
  공식 26.06 과 다른 파일에는 파일 맨 위에
  'Modified by the Hamsooni Zip project, 2026-11: …' 또는
  'Added by the Hamsooni Zip project, 2026-11: …' 주석이 있습니다.
    CPP/7zip/Archive/XarHandler.cpp — Modified: base64 로 저장된 XAR 이름 읽기 (2026-11-13)
    CPP/Common/StringConvert.cpp — Modified: 올바른 UTF-8 이름은 UTF-8 로 읽기 (2026-11-13)
    C/Sha512.c — Modified: ARM64 MinGW 에서 하드웨어 SHA-512 탐색을 끔 (2026-11-16)
    CPP/7zip/Hz/hz7.cpp, Hz/hz7.h — Added: 읽기 전용 연결부 (2026-10-30)
    CPP/7zip/Hz/hz_rng.h — Added: 가짜 cryptbase.dll 을 읽지 않게 함 (2026-11-17)
  그 밖의 파일은 공식 26.06 소스 그대로입니다.

다시 링크하기
1. 이 폴더를 햄순이zip 저장소의 vendor/7zip/ 위치에 둡니다 (files.txt 와 Hz 연결 파일을 유지).
2. 리눅스에서 저장소 루트의 ./build-windows.sh 로 윈도우 실행 파일을 다시 빌드합니다.
   llvm-mingw 와 rustup target x86_64-pc-windows-gnu 가 필요합니다.
   빌드 방법은 저장소 README 의 「빌드」 항목, 라이선스 고지는 THIRD-PARTY-NOTICES.txt 를 보세요.
3. Rust 소스 없이 다시 링크하려면 배포본 relink-kit/ 의 README.md 와 link.sh 를 보세요.
4. hamsooni-zip.exe 가 수정된 엔진과 다시 링크된 프로그램입니다.

이 소스는 실행 파일과 같은 빌드에서 함께 만들어지며, 깃허브 릴리스마다 함께 공개합니다.
주소는 https://github.com/wholog87/hamsooni-zip/releases 입니다.
파일을 받지 못하면, 요청하시면 같은 빌드의 소스를 드립니다.
"""

def main() -> None:
    dist = Path(os.environ["HZ_DIST"]) if os.environ.get("HZ_DIST") else ROOT / "dist"
    dest_dir = dist / "7zip-source"
    dest_dir.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(ROOT / "THIRD-PARTY-NOTICES.txt", dist / "THIRD-PARTY-NOTICES.txt")
    (dest_dir / "README.txt").write_text(RELINK, encoding="utf-8")
    zpath = dest_dir / "7zip-26.06-hamsooni-src.zip"
    if zpath.exists():
        zpath.unlink()
    prefix = "7zip-26.06-hamsooni"
    src = ROOT / "vendor" / "7zip"
    skip = {".o", ".obj", ".a", ".exe", ".so", ".dll", ".pyc"}
    n = 0
    with zipfile.ZipFile(zpath, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        zf.writestr(f"{prefix}/HAMSOONI-RELINK.txt", RELINK)
        for p in src.rglob("*"):
            if not p.is_file():
                continue
            if p.suffix.lower() in skip:
                continue
            zf.write(p, f"{prefix}/{p.relative_to(src).as_posix()}")
            n += 1
    print(f"wrote {zpath} ({zpath.stat().st_size} bytes, {n} files + relink note)")

if __name__ == "__main__":
    main()
