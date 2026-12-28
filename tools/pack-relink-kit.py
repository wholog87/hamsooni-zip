#!/usr/bin/env python3
"""키트 폴더(dist/<판>/<x64|arm64>/relink-kit)를 relink-kit.zip 으로 묶는다 (다시 링크한 exe 는 넣지 않음).
사용: pack-relink-kit.py [키트 폴더 zip 경로]"""
from pathlib import Path
import stat
import sys
import zipfile

root = Path(__file__).resolve().parents[1]
kit = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else root / "dist" / "relink-kit"
out = Path(sys.argv[2]).resolve() if len(sys.argv) > 2 else root / "dist" / "relink-kit.zip"
if not (kit / "link.sh").is_file():
    raise SystemExit("relink-kit/link.sh missing")
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    for p in sorted(kit.rglob("*")):
        if p.is_file() and p.name != "hamsooni-zip.exe":
            arc = Path("relink-kit") / p.relative_to(kit)
            info = zipfile.ZipInfo(str(arc).replace("\\", "/"))
            info.create_system = 3
            mode = 0o755 if p.suffix == ".sh" or p.stat().st_mode & stat.S_IXUSR else 0o644
            info.external_attr = (0o100000 | mode) << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            info.date_time = p.stat().st_mtime_ns and p.stat().st_mtime_ns
            # date_time must be a 6-tuple
            import datetime
            dt = datetime.datetime.fromtimestamp(p.stat().st_mtime)
            info.date_time = (dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second)
            z.writestr(info, p.read_bytes())
print(f"wrote {out} ({out.stat().st_size} bytes)")
