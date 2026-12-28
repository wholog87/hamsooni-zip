#!/usr/bin/env python3
"""실행 파일의 import·지연 import DLL 이 윈도우 기본 DLL 만인지 검사한다.

윈도우 시스템 DLL, api-ms-win-*, ext-ms-win-*, OPENGL32 는 허용.
MSVCP*, VCRUNTIME*, libc++, libunwind, libstdc++ 같은 재배포·런타임 DLL 이 있으면 실패(종료 코드 1).
사용: python3 tools/check-exe-imports.py <exe> [<exe>...]
"""
from __future__ import annotations

import re
import struct
import sys
from pathlib import Path

# 허용: 윈도우가 기본으로 제공하는 DLL + OpenGL (화면 그리기). 이름은 확장자 없이 소문자.
ALLOW_EXACT = {
    "kernel32", "kernelbase", "ntdll", "user32", "gdi32", "gdi32full",
    "advapi32", "sechost", "shell32", "shcore", "shlwapi", "ole32", "oleaut32",
    "combase", "rpcrt4", "imm32", "dwmapi", "uxtheme", "bcrypt", "bcryptprimitives",
    "uiautomationcore", "opengl32", "glu32",
    "ws2_32", "wsock32", "crypt32", "cryptbase", "winmm", "version", "setupapi",
    "userenv", "wintrust", "iphlpapi", "dhcpcsvc", "dhcpcsvc6", "authz", "netapi32",
    "wtsapi32", "powrprof", "cfgmgr32", "propsys", "comdlg32", "comctl32",
    "winhttp", "wininet", "dnsapi", "nsi", "mpr", "secur32", "sspicli", "normaliz",
    "wldap32", "mswsock", "ucrtbase", "msvcrt",  # OS 가 제공하는 CRT (재배포 MSVCP/VCRUNTIME 와 다름)
    "windows.storage", "winspool", "hid", "dxgi",
}
ALLOW_PREFIX = ("api-ms-win-", "ext-ms-win-")
# 항상 거절 (허용 목록에 실수로 넣어도)
DENY = re.compile(
    r"^(msvcp\d+|msvcr\d+|vcruntime\d+|concrt\d+|libc\+\+|libunwind|libstdc\+\+|libgcc.*|"
    r"libwinpthread.*|libwinpthread-1|libgcc_s_.*|unwind|pthreadgc.*)$",
    re.I,
)


def dll_stem(name: str) -> str:
    n = name.strip("\x00").split("\x00", 1)[0].strip().lower()
    if n.endswith(".dll"):
        n = n[:-4]
    elif n.endswith(".drv"):
        n = n[:-4]
    return n


def allowed(name: str) -> bool:
    s = dll_stem(name)
    if DENY.match(s):
        return False
    if s in ALLOW_EXACT or s.startswith(ALLOW_PREFIX):
        return True
    return False


def _u16(d: bytes, o: int) -> int:
    return struct.unpack_from("<H", d, o)[0]


def _u32(d: bytes, o: int) -> int:
    return struct.unpack_from("<I", d, o)[0]


def rva_to_off(sections: list[tuple[int, int, int, int]], rva: int) -> int | None:
    for va, sz, raw, rawsz in sections:
        span = max(sz, rawsz)
        if va <= rva < va + span:
            return raw + (rva - va)
    return None


def read_cstr(data: bytes, off: int) -> str:
    if off < 0 or off >= len(data):
        return ""
    end = data.find(b"\x00", off)
    if end < 0:
        end = min(len(data), off + 256)
    return data[off:end].decode("ascii", errors="replace")


def pe_import_dlls(path: Path) -> tuple[list[str], list[str]]:
    data = path.read_bytes()
    if data[:2] != b"MZ":
        raise SystemExit(f"PE 가 아님: {path}")
    e_lfanew = _u32(data, 0x3C)
    if data[e_lfanew:e_lfanew + 4] != b"PE\x00\x00":
        raise SystemExit(f"PE 서명이 없음: {path}")
    coff = e_lfanew + 4
    nsec = _u16(data, coff + 2)
    opt_sz = _u16(data, coff + 16)
    opt = coff + 20
    magic = _u16(data, opt)
    if magic == 0x20B:  # PE32+
        dd = opt + 112
    elif magic == 0x10B:  # PE32
        dd = opt + 96
    else:
        raise SystemExit(f"알 수 없는 PE 형식 0x{magic:x}: {path}")
    sec0 = opt + opt_sz
    sections = []
    for i in range(nsec):
        s = sec0 + i * 40
        va, vsz = _u32(data, s + 12), _u32(data, s + 8)
        raw, rawsz = _u32(data, s + 20), _u32(data, s + 16)
        sections.append((va, vsz, raw, rawsz))

    def dir_rva_sz(idx: int) -> tuple[int, int]:
        o = dd + idx * 8
        return _u32(data, o), _u32(data, o + 4)

    def walk_import(rva: int, size: int, name_off_in_desc: int, desc_size: int) -> list[str]:
        if rva == 0 or size == 0:
            return []
        off = rva_to_off(sections, rva)
        if off is None:
            return []
        out: list[str] = []
        i = 0
        while True:
            base = off + i * desc_size
            if base + desc_size > len(data):
                break
            # 전부 0 이면 끝
            if data[base:base + desc_size] == b"\x00" * desc_size:
                break
            name_rva = _u32(data, base + name_off_in_desc)
            if name_rva:
                no = rva_to_off(sections, name_rva)
                if no is not None:
                    out.append(read_cstr(data, no))
            i += 1
            if i > 512:
                break
        return out

    # IMAGE_IMPORT_DESCRIPTOR: OriginalFirstThunk, TimeDateStamp, ForwarderChain, Name, FirstThunk (20 bytes). Name at +12
    imp = walk_import(*dir_rva_sz(1), 12, 20)
    # IMAGE_DELAYLOAD_DESCRIPTOR (32 bytes). DllNameRVA at +4 (Attributes + szName)
    delay = walk_import(*dir_rva_sz(13), 4, 32)
    return imp, delay


def check(path: Path) -> int:
    imp, delay = pe_import_dlls(path)
    bad = []
    seen = set()
    for kind, names in (("import", imp), ("delay", delay)):
        for n in names:
            key = dll_stem(n)
            if not key or key in seen:
                continue
            seen.add(key)
            if not allowed(n):
                bad.append(f"{n} ({kind})")
    print(f"{path}: import {len(imp)}개, delay {len(delay)}개")
    for n in sorted({dll_stem(x) for x in imp + delay}):
        mark = "ok" if allowed(n) else "BAD"
        print(f"  {mark}  {n}")
    if bad:
        print(f"실패: 윈도우 기본 DLL 이 아닌 import: {', '.join(bad)}")
        return 1
    print(f"ok {path.name}: 허용된 DLL 만 씀")
    return 0


def main() -> int:
    if len(sys.argv) < 2:
        print("usage: check-exe-imports.py <exe> [<exe>...]", file=sys.stderr)
        return 2
    rc = 0
    for a in sys.argv[1:]:
        rc |= check(Path(a))
    return rc


if __name__ == "__main__":
    sys.exit(main())
