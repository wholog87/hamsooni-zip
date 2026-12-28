#!/usr/bin/env python3
"""libarchive 테스트 모음(공개)에서 실제 제3자 샘플(.uu)을 받아 풀어 tests/fixtures/third/ 에 둔다 (한 번 받아 커밋해 두므로 일반 테스트에는 네트워크가 필요 없음).
출처: https://github.com/libarchive/libarchive/tree/master/libarchive/test  (각 파일은 원 저작자의 테스트 데이터)"""
import binascii, os, sys, urllib.request
BASE = "https://raw.githubusercontent.com/libarchive/libarchive/master/libarchive/test/"
NAMES = [
 "test_read_format_cpio_svr4_gzip_rpm.rpm", "test_read_format_cpio_svr4_bzip2_rpm.rpm",
 "test_read_format_lha_lh0.lzh", "test_read_format_lha_lh6.lzh", "test_read_format_lha_lh7.lzh", "test_read_format_lha_header0.lzh", "test_read_format_lha_header3.lzh",
 "test_read_format_lha_filename_cp932.lzh", "test_read_format_lha_withjunk.lzh", "test_read_format_lha_oversize_header.lzh", "test_fuzz.lzh",
 "test_read_format_cab_1.cab", "test_read_format_cab_2.cab", "test_read_format_cab_3.cab", "test_read_format_cab_lzx_16bit.cab", "test_read_format_cab_lzx_e8.cab",
 "test_read_format_cab_lzx_oob.cab", "test_read_format_cab_lzx_invalid_history.cab", "test_read_format_cab_skip_malformed.cab", "test_read_format_cab_multi.p1.cab", "test_read_format_cab_multi.p2.cab", "test_fuzz.cab",
 "test_read_format_xar_doublelink.xar", "test_read_format_xar_atou64_overread.xar", "test_read_format_xar_invalid_seek_offset.xar",
 "test_compat_lzip_1.tlz", "test_compat_lzip_3.lz", "test_compat_lzma_1.tlz", "test_compat_lz4_1.tar.lz4", "test_compat_lz4_B4BD.tar.lz4",
 "test_read_format_zip_sfx", "test_read_format_rar_sfx.exe", "test_read_format_7zip_sfx_pe.exe",
 "test_read_format_cpio_filename_utf8_jp.cpio", "test_read_format_cpio_bin_le.cpio",
]
out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "tests", "fixtures", "third")
os.makedirs(out, exist_ok=True)
for n in NAMES:
    url = BASE + n + ".uu"
    try:
        txt = urllib.request.urlopen(url, timeout=30).read().decode("latin-1")
    except Exception as e:
        print("SKIP", n, e); continue
    data = bytearray(); name = n; started = False
    for line in txt.splitlines():
        if line.startswith("begin"):
            started = True; continue
        if not started: continue
        if line.strip() == "end": break
        if not line or line == "`": continue
        try: data += binascii.a2b_uu(line)
        except binascii.Error:
            data += binascii.a2b_uu(line[:(((ord(line[0]) - 32) & 63) * 4 + 2) // 3 + 1 if False else len(line)])
    open(os.path.join(out, n), "wb").write(bytes(data)); print("ok", n, len(data))
