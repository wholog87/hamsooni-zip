# 햄순이zip LGPL 다시 링크 키트 / Relink kit

이 폴더만으로 7-Zip 엔진을 고친 뒤 윈도우 실행 파일을 다시 링크할 수 있습니다.
Rust 소스는 들어 있지 않습니다. 제공되는 것은 이 빌드의 오브젝트·정적 라이브러리와 링크 명령입니다.

With this folder you can rebuild the Windows executable after modifying the 7-Zip engine.
It does not include Rust source. It contains the object files / static libraries from this exact build and the link command.

## 구성 / Contents

- `7zip/libhz7c.a`, `7zip/libhz7cpp.a` — 공식 7-Zip 26.06 + 읽기 전용 연결부(`Hz/hz7.cpp`, `Hz/hz7.h`, 추가일 2026-10-30) + 강제 포함 헤더 `Hz/hz_rng.h`(2026-11-17, 모든 7-Zip 파일에 `-include` 로 들어감: 난수를 `hz_RtlGenRandom`(advapi32 RtlGenRandom)으로 받아 exe 옆의 가짜 `cryptbase.dll` 을 읽지 않음), 고친 공식 파일 3개(XarHandler.cpp, StringConvert.cpp, C/Sha512.c — Sha512.c 는 ARM64 MinGW 에서만 하드웨어 SHA-512 탐색을 끔; 7zip-source README 참고). GNU LGPL 2.1 (RAR 관련 파일은 unRAR 제한).
  공식 26.06 에서 고친·추가한 파일에는 파일 맨 위에 `Modified by the Hamsooni Zip project, 2026-11: …` 또는 `Added by the Hamsooni Zip project, 2026-11: …` 주석이 있습니다.
  - `CPP/7zip/Archive/XarHandler.cpp` — Modified: base64 로 저장된 XAR 이름 읽기
  - `CPP/Common/StringConvert.cpp` — Modified: 올바른 UTF-8 이름은 UTF-8 로 읽기
  - `C/Sha512.c` — Modified: ARM64 MinGW 에서 하드웨어 SHA-512 탐색을 끔
  - `CPP/7zip/Hz/hz7.cpp`, `Hz/hz7.h` — Added: 읽기 전용 연결부
  - `CPP/7zip/Hz/hz_rng.h` — Added: RtlGenRandom 을 `hz_RtlGenRandom` 으로 보냄
- `resources/hamsooni_res.o` — 아이콘·버전 리소스.
- `rest/` — 그 밖의 링크 입력(Rust 크레이트·표준 라이브러리 rlib, 런타임 오브젝트 등). Rust 소스 아님.
- `libs/` — 링크에 필요한 import/런타임 라이브러리(gccshim libc++·libunwind, `windows` 크레이트).
- `link.sh` — 이 빌드의 정확한 링크 명령. x86_64 키트는 llvm-mingw `x86_64-w64-mingw32-gcc`, ARM64 키트(`dist/arm64/relink-kit.zip`)는 `aarch64-w64-mingw32-clang` 용입니다.
- `link-args.txt`, `CONTENTS.txt`

## 다시 링크하는 방법 / How to relink

1. 7-Zip 소스를 고칩니다. 대응 소스는 배포본 `7zip-source/` 또는 저장소 `vendor/7zip/` 입니다.
2. 같은 플래그로 `libhz7c.a` / `libhz7cpp.a` 를 다시 만듭니다 (`build.rs` 참고: `-DZ7_ST -DNDEBUG`, C++14, Windows면 `UNICODE`, `files.txt` + `Hz/hz7.cpp`, 모든 파일에 `-include CPP/7zip/Hz/hz_rng.h`, whole-archive). `hz_rng.h` 를 빼면 `hz_RtlGenRandom` 대신 시스템 DLL 을 직접 찾게 되어 보안 보강이 빠집니다.
3. 이 키트의 `7zip/` 안에 같은 파일 이름으로 덮어씁니다.
4. llvm-mingw (UCRT, x86_64 키트는 x86_64 / ARM64 키트는 aarch64 컴파일러) 를 PATH 에 넣고:

```bash
chmod +x link.sh   # zip 에서 풀면 필요할 수 있습니다 / may be needed after unzip
./link.sh
```

`HZ_REAL_LINKER=/path/to/x86_64-w64-mingw32-gcc ./link.sh` 로 링커를 지정할 수 있습니다.

5. 같은 폴더에 `hamsooni-zip.exe` 가 생깁니다.

링크에 쓰인 C++ 런타임은 llvm-mingw 의 **libc++** 입니다 (이 빌드에서는 `libstdc++.a` 라는 이름의 shim 으로 넣었습니다). libunwind 도 함께 쓰입니다. libstdc++ 원본은 링크하지 않았습니다.

## 라이선스 / Licence

7-Zip 부분은 GNU LGPL 2.1 (또는 그 이후)에 따라 수정하고 다시 링크할 수 있습니다.
이용 조건은 배포본의 `TERMS.txt`, 제3자 고지는 `THIRD-PARTY-NOTICES.txt`를 보십시오.
