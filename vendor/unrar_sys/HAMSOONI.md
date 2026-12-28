# Hamsooni patch of unrar_sys 0.5.8

- Original Rust bindings/build wrapper: unrar_sys 0.5.8, https://crates.io/crates/unrar_sys (MIT OR Apache-2.0).
- C++ source replaced by the official stable UnRAR source listed at https://www.rarlab.com/rar_add.htm on 2026-11-22 KST:
  https://www.rarlab.com/rar/unrarsrc-7.2.7.tar.gz
  SHA-256: 01d903a7dcf413cb2925696d7796e48e38d471f79bfe7ef3ad2aebf6c12dbefd
- version.hpp: **7.23** (RARVER_MINOR 23, RARVER_BETA 0), 2026-06-27. The `7.2.7` in the URL is the source package name for the 7.23 release, not version 7.27.
- UnRAR license/restrictions: vendor/unrar/license.txt. Extraction only.
  Official restriction (paragraph 2) in full:

  UnRAR source code may be used in any software to handle
  RAR archives without limitations free of charge, but cannot be
  used to develop RAR (WinRAR) compatible archiver and to
  re-create RAR compression algorithm, which is proprietary.
  Distribution of modified UnRAR source code in separate form
  or as a part of other software is permitted, provided that
  full text of this paragraph, starting from "UnRAR source code"
  words, is included in license, or in documentation if license
  is not available, and in source code comments of resulting package.
- Bindings match DLL API 10 OpenArchiveDataEx (MarkOfTheWeb; no MaxDiskWrite/MaxAllocate/MaxRuntime — those arrived in API 11 / 7.30).
- Build wrapper uses TARGET OS instead of host cfg (cross-compiles isnt/motw), adds largepage.cpp and advapi32.
- Hamsooni's src/rar.rs serializes list/extract because UnRAR has shared global error state.
- MinGW cross build: os.hpp/isnt.cpp include names lowercased (sddl.h, powrprof.h, wbemidl.h).
- arcread.cpp (X2): RAR 3.x/4.x headers from RAR for Unix (HostOS=Unix) that carry UTF-8 names without
  the Unicode flag are decoded as UTF-8 when the bytes are valid UTF-8 and contain non-ASCII characters.
- src/lib.rs (X3): the four DLL structs are `#[repr(C, packed)]` to match `#pragma pack(push, 1)` in dll.hpp.
- raros.hpp/os.hpp: ARM64 Windows is recognized via `__aarch64__` as well as `_M_ARM64` (llvm-mingw does not define `_M_ARM64`). No effect on x64 builds.
