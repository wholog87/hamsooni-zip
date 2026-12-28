#!/usr/bin/env python3
"""윈도우 실행 파일에 들어가는(또는 빌드에 쓰인) 제3자 라이선스를 THIRD-PARTY-NOTICES.txt 로 모은다."""
from __future__ import annotations

import json
import re
import subprocess
import textwrap
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
REG = next(Path.home().joinpath(".cargo/registry/src").glob("*"))
SEVEN = ROOT / "vendor/7zip/DOC"


TARGETS = ("x86_64-pc-windows-gnu", "aarch64-pc-windows-gnullvm")
TARGET_TAG = {"x86_64-pc-windows-gnu": "x86_64만", "aarch64-pc-windows-gnullvm": "ARM64만"}


def cargo_tree_target(target: str) -> set[tuple[str, str]]:
    out = subprocess.check_output(
        ["cargo", "tree", "--target", target, "-e", "normal,build", "--prefix", "none"],
        cwd=ROOT,
        text=True,
    )
    pkgs = set()
    for line in out.splitlines():
        m = re.match(r"([A-Za-z0-9_-]+) v([0-9][^ ]*)", line.strip())
        if m and m.group(1) != "hamsooni-zip":
            pkgs.add((m.group(1), m.group(2)))
    return pkgs


def cargo_tree_pkgs() -> tuple[list[tuple[str, str]], dict[tuple[str, str], str]]:
    """두 윈도우 배포 타깃(x86_64, ARM64)의 크레이트를 합친다. 한쪽에만 있는 것은 표시."""
    per = {t: cargo_tree_target(t) for t in TARGETS}
    allp = set().union(*per.values())
    only = {}
    for k in allp:
        has = [t for t in TARGETS if k in per[t]]
        if len(has) == 1:
            only[k] = TARGET_TAG[has[0]]
    return sorted(allp), only


def cargo_meta() -> dict[tuple[str, str], dict]:
    raw = subprocess.check_output(["cargo", "metadata", "--format-version", "1"], cwd=ROOT)
    meta = json.loads(raw)
    return {(p["name"], p["version"]): p for p in meta["packages"]}


def read(p: Path) -> str:
    return p.read_text(encoding="utf-8", errors="replace").strip() + "\n"


def main() -> None:
    pkgs, only = cargo_tree_pkgs()
    rustc_ver = subprocess.check_output(["rustc", "--version"], text=True).split()[1]
    meta = cargo_meta()
    by_lic: dict[str, list[str]] = defaultdict(list)
    rows = []
    for name, ver in pkgs:
        p = meta.get((name, ver))
        lic = (p.get("license") if p else None) or "UNKNOWN"
        repo = (p.get("repository") if p else None) or ""
        by_lic[lic].append(f"{name} {ver}")
        rows.append((name, ver, lic, repo + (f"  ({only[(name, ver)]})" if (name, ver) in only else "")))

    # 선택 가능한 이중 라이선스는 배포에 문제 없는 쪽을 고른다고 명시
    elect = {
        "Apache-2.0 OR GPL-2.0-only": "Apache-2.0",
        "MIT OR Apache-2.0 OR LGPL-2.1-or-later": "MIT OR Apache-2.0",
    }

    parts: list[str] = []
    parts.append(
        textwrap.dedent(
            """\
            햄순이zip — 제3자 오픈소스 라이선스 안내
            ========================================

            이 파일은 햄순이zip 실행 파일에 포함되거나, 그 실행 파일을 만들 때 쓰인
            오픈소스 구성 요소의 라이선스를 알리기 위한 것입니다. 이 고지를 적용해도
            프로그램의 기능·속도·동작은 달라지지 않습니다.

            햄순이zip 자체 코드는 MIT 라이선스입니다 (저작권 Hamsooni Zip 개발자,
            전문은 LICENSE, Cargo.toml 의 license = "MIT"). 이 MIT 는 아래 제3자 구성
            요소의 라이선스를 바꾸지 않습니다: 1. 7-Zip (GNU LGPL 2.1+, RAR 관련 파일은
            unRAR 제한 추가), 2. UnRAR (unRAR 라이선스), 5. Rust 크레이트·6. 글꼴 (각자 라이선스).

            그림·아이콘 자산의 출처(생성형 그림으로 만들어 편집한 것과 자체 제작)는
            ASSETS-NOTICE.md 에 적어 두었습니다.

            윈도우 x86_64 와 ARM64 실행 파일 둘 다를 기준으로 모았습니다 (cargo metadata +
            cargo tree -e normal,build, --target x86_64-pc-windows-gnu 와
            --target aarch64-pc-windows-gnullvm 을 합침). 한쪽 실행 파일에만 들어가는
            크레이트는 5절 목록에 (x86_64만) / (ARM64만) 으로 표시했습니다. 다른 운영체제
            전용 크레이트는 넣지 않았습니다.


            1. 7-Zip 엔진 (정적 링크) — 공식 소스 26.06
            ------------------------------------------
            저작권: 7-Zip Copyright (C) 1999-2026 Igor Pavlov.

            이 프로그램은 7-Zip 26.06 소스를 정적 링크합니다. 라이선스는 GNU LGPL 2.1
            (또는 그 이후 버전)이며, 일부 파일은 BSD 2/3항, 일부는 public domain 입니다.
            CPP/7zip/Compress/Rar* 등 RAR 관련 파일은 GNU LGPL 에 더해 아래 unRAR 제한이
            함께 적용됩니다.

            햄순이zip 은 이 엔진을 여러 형식을 풀기 위한 읽기 전용 경로로 씁니다.
            엔진에 손대기 위해 추가한 파일은 읽기 전용 얇은 연결부뿐입니다.
              - vendor/7zip/CPP/7zip/Hz/hz7.cpp
              - vendor/7zip/CPP/7zip/Hz/hz7.h
              - vendor/7zip/CPP/7zip/Hz/hz_rng.h (build.rs 가 7-Zip 을 컴파일할 때 강제로
                포함. 난수를 시스템 advapi32 의 RtlGenRandom 으로 받아, 같은 폴더에 놓인
                가짜 cryptbase.dll 을 읽지 않게 함)
            연결부를 추가한 날짜: 2026-10-30 (Asia/Seoul).
            공식 소스에서 고친 파일과, 햄순이가 새로 넣은 파일에는
            'Modified by the Hamsooni Zip project, 2026-11: …' 또는
            'Added by the Hamsooni Zip project, 2026-11: …' 머리 주석을 달았습니다.
            공식 26.06 과 다른 파일(2026-11-17 공식 소스와 대조):
              - vendor/7zip/CPP/7zip/Archive/XarHandler.cpp — Modified: base64 로 저장된 XAR 이름 읽기 (2026-11-13)
              - vendor/7zip/CPP/Common/StringConvert.cpp — Modified: 올바른 UTF-8 이름은 UTF-8 로 읽기 (2026-11-13)
              - vendor/7zip/C/Sha512.c — Modified: ARM64 MinGW 빌드에서만 하드웨어 SHA-512 탐색을 끔 (2026-11-16)
              - vendor/7zip/CPP/7zip/Hz/hz7.cpp, Hz/hz7.h — Added: 읽기 전용 연결부 (2026-10-30)
              - vendor/7zip/CPP/7zip/Hz/hz_rng.h — Added: RtlGenRandom 을 hz_RtlGenRandom 으로 받아 가짜 cryptbase.dll 을 읽지 않게 함 (2026-11-17)
            그 밖의 7-Zip 소스 파일은 공식 26.06 소스(2026-11-06 공개) 그대로입니다.

            LGPL 에 따라, 이 빌드에 쓰인 7-Zip 소스(위 연결부 포함)는 배포 폴더
            7zip-source/ 안의 zip 과 저장소의 vendor/7zip/ 에서 받을 수 있습니다.
            소스를 고친 뒤 다시 링크하는 방법은 같은 폴더의 README.txt (또는 이 파일
            아래 「다시 링크하기」)를 보세요.

            7-Zip 쪽 라이선스 전문은 이 파일 뒤쪽에 있습니다.


            2. unRAR (RAR 풀기 전용)
            ------------------------
            저작권: Alexander L. Roshal.

            햄순이zip 은 RAR 압축 파일을 풀기만 하며, RAR(또는 WinRAR 호환) 형식으로
            만드는 기능은 없습니다. 압축 만들기 형식은 ZIP, 7Z, TAR/TAR.GZ/TAR.XZ/TAR.ZST
            뿐입니다.

            RAR 풀기는 다음 두 경로에 unRAR 계열 소스가 들어 있습니다.
              - Rust 크레이트 unrar_sys 0.5.8 (공식 unRAR 소스 FFI, MIT OR Apache-2.0
                래퍼 + 공식 UnRAR 7.23 안정판, 2026-06-27 소스로 교체)
              - 정적 링크한 7-Zip 26.06 안의 RAR 풀기 파일 (LGPL + unRAR 제한)

            unRAR 소스는 RAR 압축 알고리즘을 다시 만들거나, RAR/WinRAR 호환 압축
            프로그램을 개발하는 데 쓸 수 없습니다. 아래 두 전문(7-Zip 동봉본과
            unrar_sys 동봉본, 문구가 조금 다름)을 모두 포함합니다.


            3. 다시 링크하기 (7-Zip, GNU LGPL)
            ----------------------------------
            7-Zip 엔진은 Rust 빌드 스크립트(build.rs)가 vendor/7zip 소스를 컴파일해
            실행 파일에 정적 링크합니다.

            1) 배포본의 7zip-source/ 안에 있는 zip 을 풀거나, 저장소의 vendor/7zip/ 을
               씁니다. 이 안에 공식 7-Zip 26.06 소스와 햄순이 연결 파일(Hz/hz7.cpp,
               Hz/hz7.h, Hz/hz_rng.h)이 들어 있습니다.
            2) 소스를 수정합니다. files.txt 목록과 Hz 연결 파일은 유지하세요.
               (build.rs 가 files.txt 의 파일과 Hz/hz7.cpp 를 컴파일하고, 모든 7-Zip 파일에
               Hz/hz_rng.h 를 강제로 포함합니다. 다시 컴파일할 때도 같은 옵션
               -include Hz/hz_rng.h 를 쓰세요.)
            3) 소스를 공개하지 않고 다시 링크하려면 배포본 relink-kit/ 을 씁니다.
               7zip/libhz7c.a 와 7zip/libhz7cpp.a 를 고친 라이브러리로 바꾼 뒤
               llvm-mingw 의 x86_64-w64-mingw32-gcc 로 ./link.sh 를 실행합니다.
               설명은 relink-kit/README.md 에 있습니다.
            4) 전체 소스가 있으면 저장소 루트의 ./build-windows.sh 로도 다시 빌드할
               수 있습니다. llvm-mingw 와 rustup target x86_64-pc-windows-gnu 가
               필요합니다. 빌드 방법은 README 의 「빌드」 항목을 보세요.
            5) 만들어진 실행 파일이 수정된 엔진과 다시 링크된 프로그램입니다.

            이 과정을 위한 소스(7zip-source/ 의 zip)와 다시 링크 키트(relink-kit.zip)는
            같은 빌드에서 실행 파일과 함께 만들어집니다. 깃허브 릴리스마다 함께 공개하며,
            주소는 https://github.com/wholog87/hamsooni-zip/releases 입니다.
            파일을 받지 못하면, wholog.kr@gmail.com 으로
            요청하시면 같은 빌드의 소스와
            다시 링크 키트를 드립니다.
            실행 파일 옆에 둘 수 없는 배포(예: 마이크로소프트 스토어 꾸러미)에서는
            꾸러미 안에 이 고지 파일·GNU LGPL 전문·UnRAR 라이선스를 넣고, 배포 주소에서
            소스와 다시 링크 키트를 받을 수 있다고 안내합니다.


            4. 이중 라이선스에서 고른 쪽
            ----------------------------
            아래 크레이트는 여러 라이선스 중 하나를 고를 수 있습니다. 햄순이zip 배포는
            다음처럼 오픈소스 전용(copyleft 강제 없음) 쪽을 선택합니다.
              - self_cell 1.3.0 (Apache-2.0 OR GPL-2.0-only) → Apache-2.0
              - r-efi (MIT OR Apache-2.0 OR LGPL-2.1-or-later) → MIT OR Apache-2.0

            그 밖의 MIT OR Apache-2.0, Unlicense OR MIT 등도 같은 취지로 각 조합에서
            MIT, Apache-2.0, Unlicense, BSD, Zlib, 0BSD, CC0, ISC 중 허용되는 쪽을
            쓰면 됩니다.


            5. 윈도우 실행 파일에 쓰인 Rust 크레이트 목록
            --------------------------------------------
            이름, 버전, crates.io 라이선스 표기, 저장소 주소입니다.
            """
        )
    )

    parts.append(f"(총 {len(rows)}개)\n")
    width = max(len(n) for n, *_ in rows)
    for name, ver, lic, repo in rows:
        parts.append(f"  {name:{width}}  {ver:12}  {lic}  {repo}\n")

    parts.append("\n라이선스 표기별 개수:\n")
    for lic, names in sorted(by_lic.items(), key=lambda kv: (-len(kv[1]), kv[0])):
        note = f"  → 배포 시 {elect[lic]} 선택" if lic in elect else ""
        parts.append(f"  {len(names):3d}  {lic}{note}\n")

    parts.append(
        textwrap.dedent(
            """

            6. 글꼴 (egui / epaint_default_fonts)
            ------------------------------------
            화면 글꼴은 epaint_default_fonts 에 동봉된 다음 글꼴을 씁니다.
              - Ubuntu Light — Ubuntu Font Licence 1.0
              - Noto Emoji 등 (SIL Open Font License 1.1)
              - Hack — MIT (DejaVu public domain, Bitstream Vera 라이선스 포함)
              - emoji-icon-font — MIT
            전문은 아래에 있습니다.

            아이콘(형식 배지)의 글자는 Nunito 글꼴(저작권 The Nunito Project Authors,
            SIL Open Font License 1.1)로 그린 그림입니다. 글꼴 파일 자체는 실행 파일에
            넣지 않고 배포하지도 않습니다. SIL OFL 1.1 전문은 아래에 있습니다.


            HWP 미리 보기 출처
            -----------------
            본 제품은 한컴의 HWP 문서 파일(.hwp) 공개 문서를 참고하여 개발하였습니다.
            This product was developed with reference to Hancom's publicly available HWP document file (.hwp) specification.
            한컴 프로그램·뷰어·글꼴을 묶거나 재배포하지 않습니다. 미리 보기는 공개 규격으로 글만 보여 줍니다.


            7. 라이선스 전문
            ----------------
            """
        )
    )

    def section(title: str, body: str) -> None:
        parts.append(f"\n----- {title} -----\n\n")
        parts.append(body if body.endswith("\n") else body + "\n")

    section("7-Zip 26.06 라이선스 (vendor/7zip/DOC/License.txt)", read(SEVEN / "License.txt"))
    section("GNU LGPL 2.1 (vendor/7zip/DOC/copying.txt)", read(SEVEN / "copying.txt"))
    section("unRAR 라이선스 — 7-Zip 26.06 동봉본 (vendor/7zip/DOC/unRarLicense.txt)", read(SEVEN / "unRarLicense.txt"))
    section(
        "unRAR 라이선스 — UnRAR 7.23 안정판 소스 동봉본 (vendor/unrar_sys/vendor/unrar/license.txt)",
        read(ROOT / "vendor/unrar_sys/vendor/unrar/license.txt"),
    )
    section("bzip2 1.0.6 (libbz2-rs-sys 0.2.6 LICENSE)", read(REG / "libbz2-rs-sys-0.2.6" / "LICENSE"))
    # libdeflate C (MIT). 크레이트 루트 LICENSE 는 9절에서 모음. 묶인 C 소스는 하위 폴더라 여기에 전문을 싣는다.
    section("libdeflate 1.27 (libdeflate-sys 1.27.1 libdeflate/COPYING, MIT)", read(REG / "libdeflate-sys-1.27.1" / "libdeflate" / "COPYING"))
    section("ISC (libloading 0.8.9 LICENSE)", read(REG / "libloading-0.8.9" / "LICENSE"))
    section("SIL Open Font License 1.1 (epaint_default_fonts fonts/OFL.txt)", read(REG / "epaint_default_fonts-0.36.2" / "fonts/OFL.txt"))
    section("Ubuntu Font Licence 1.0 (epaint_default_fonts fonts/UFL.txt)", read(REG / "epaint_default_fonts-0.36.2" / "fonts/UFL.txt"))
    section("Hack / Bitstream Vera (epaint_default_fonts fonts/Hack-Regular.txt)", read(REG / "epaint_default_fonts-0.36.2" / "fonts/Hack-Regular.txt"))
    section("emoji-icon-font MIT (epaint_default_fonts)", read(REG / "epaint_default_fonts-0.36.2" / "fonts/emoji-icon-font-mit-license.txt"))
    section("Unicode License v3 (unicode-ident 1.0.27 LICENSE-UNICODE)", read(REG / "unicode-ident-1.0.27" / "LICENSE-UNICODE"))
    section("Apache License 2.0 (unicode-ident 1.0.27 LICENSE-APACHE)", read(REG / "unicode-ident-1.0.27" / "LICENSE-APACHE"))
    section("MIT License (unicode-ident 1.0.27 LICENSE-MIT, 대표 전문)", read(REG / "unicode-ident-1.0.27" / "LICENSE-MIT"))


    # 런타임 (Rust std, mingw-w64, libc++ / libunwind)
    rust_sys = Path(subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip())
    mingw = Path.home() / "tools/llvm-mingw-20261020-ucrt-ubuntu-22.04-x86_64"
    mingw_rt = mingw / "x86_64-w64-mingw32/share/mingw32"

    parts.append(
        textwrap.dedent(
            """

            8. 런타임 (실행 파일에 정적 링크됨)
            ----------------------------------
            - Rust 표준 라이브러리 (rustc RUSTC_VER, 타깃 x86_64-pc-windows-gnu 와
              aarch64-pc-windows-gnullvm):
              MIT OR Apache-2.0. 저작권: The Rust Project Developers.
            - mingw-w64 런타임 (llvm-mingw UCRT, 정적 링크): MinGW-w64 런타임 라이선스
              모음. 아래 COPYING.MinGW-w64-runtime.txt 전문을 포함합니다.
            - C++ 런타임: llvm-mingw 의 libc++ (이 빌드에서는 libstdc++.a 라는 이름의
              shim 으로 링크). libstdc++ 원본은 쓰지 않았습니다.
            - 언와인드: llvm-mingw 의 libunwind (libgcc_eh.a shim).
              libc++ 와 libunwind 는 Apache License 2.0 with LLVM Exceptions
              (툴체인 LICENSE.TXT)를 따릅니다.

            """
        ).replace("RUSTC_VER", rustc_ver)
    )

    # 크레이트 전문 + 저작권 줄 (cargo-about 과 같은 목적)
    parts.append("\n9. 크레이트 라이선스 전문과 저작권 줄\n------------------------------------\n")
    parts.append("각 크레이트 패키지 디렉터리에서 LICENSE* / COPYING / COPYRIGHT 파일을 모았습니다.\n같은 본문은 한 번만 싣고, 해당 크레이트를 적습니다.\n\n")

    def crate_lic_files(name: str, ver: str) -> list[Path]:
        p = meta.get((name, ver))
        if not p:
            return []
        root = Path(p["manifest_path"]).parent
        names = []
        for pat in ("LICENSE*", "LICENCE*", "COPYING*", "COPYRIGHT*", "NOTICE*"):
            names.extend(root.glob(pat))
        out = []
        for f in names:
            if f.is_file() and f.stat().st_size < 400_000 and f.suffix.lower() not in {".md"}:
                out.append(f)
        return sorted(set(out))

    groups: dict[str, list[str]] = {}
    copyrights: list[str] = []
    for name, ver, lic, repo in rows:
        files = crate_lic_files(name, ver)
        for f in files:
            body = read(f)
            groups.setdefault(body, []).append(f"{name} {ver} ({f.name})")
            for line in body.splitlines():
                if re.search(r"copyright|\(c\)|©", line, re.I) and len(line) < 240:
                    copyrights.append(f"{name} {ver}: {line.strip()}")

    if copyrights:
        parts.append("저작권 줄 (라이선스 파일에서 수집):\n")
        seen_c = set()
        for line in copyrights:
            if line not in seen_c:
                seen_c.add(line)
                parts.append(f"  {line}\n")
        parts.append("\n")

    for body, users in groups.items():
        title = ", ".join(users[:8]) + (" …" if len(users) > 8 else "")
        section(f"크레이트 라이선스 — {title}", body)

    def maybe(title: str, path: Path) -> None:
        if path.is_file():
            section(title, read(path))

    maybe("Rust 표준 라이브러리 MIT (rustc sysroot)", rust_sys / "share/doc/rust/html/static.files/LICENSE-MIT-23f18e03.txt")
    maybe("Rust 표준 라이브러리 Apache-2.0 (rustc sysroot)", rust_sys / "share/doc/rust/html/static.files/LICENSE-APACHE-a60eea81.txt")
    maybe("llvm-mingw / LLVM Apache-2.0 with LLVM Exceptions (LICENSE.TXT)", mingw / "LICENSE.TXT")
    maybe("mingw-w64 런타임 (COPYING.MinGW-w64-runtime.txt)", mingw_rt / "COPYING.MinGW-w64-runtime.txt")
    maybe("mingw-w64 (COPYING.MinGW-w64.txt)", mingw_rt / "COPYING.MinGW-w64.txt")
    maybe("winpthreads (COPYING.winpthreads.txt)", mingw_rt / "COPYING.winpthreads.txt")

    parts.append(
        textwrap.dedent(
            """
            ----- BSD 2-Clause / BSD 3-Clause, Zlib, Boost (BSL-1.0), 0BSD, CC0, Unlicense -----

            해당 크레이트의 crates.io 표기를 따릅니다. 위에서 모은 패키지 파일에 전문이
            있으면 그것을 따릅니다. BSL-1.0 은 Boost Software License 1.0 입니다.

            이 파일 끝.
            """
        )
    )

    text = "".join(parts)
    required = (
        "unRAR license restriction",
        "The \"GNU LGPL\" with \"unRAR license restriction\"",
        "----- unRAR 라이선스 — 7-Zip 26.06 동봉본 (vendor/7zip/DOC/unRarLicense.txt) -----",
        "----- unRAR 라이선스 — UnRAR 7.23 안정판 소스 동봉본 (vendor/unrar_sys/vendor/unrar/license.txt) -----",
        "cannot be used to re-create the RAR compression algorithm",
        "The source code of unRAR utility is freeware",
    )
    missing = [s for s in required if s not in text]
    if missing:
        raise SystemExit("THIRD-PARTY-NOTICES 에 unRAR 라이선스 문단이 빠졌습니다: " + "; ".join(missing))
    dest = ROOT / "THIRD-PARTY-NOTICES.txt"
    if dest.is_file() and dest.read_text(encoding="utf-8") == text:
        print(f"unchanged {dest} ({len(text)} bytes, {text.count(chr(10))} lines, {len(rows)} crates)")
    else:
        dest.write_text(text, encoding="utf-8")
        print(f"wrote {dest} ({len(text)} bytes, {text.count(chr(10))} lines, {len(rows)} crates)")


if __name__ == "__main__":
    main()
