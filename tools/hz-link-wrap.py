#!/usr/bin/env python3
"""llvm-mingw 링커 래퍼: 최종 exe 링크 입력을 dist/relink-kit 에 모아 다시 링크할 수 있게 한다."""
from __future__ import annotations

import os
import shlex
import shutil
import subprocess
import sys
from pathlib import Path

INPUT_EXTS = {".o", ".obj", ".a", ".lib", ".rlib", ".res", ".so", ".dll", ".def"}


def expand(args: list[str]) -> list[str]:
    out: list[str] = []
    for a in args:
        if a.startswith("@") and Path(a[1:]).is_file():
            text = Path(a[1:]).read_text(encoding="utf-8", errors="replace")
            out.extend(expand(shlex.split(text, posix=True)))
        else:
            out.append(a)
    return out


def is_link_artifact(path: Path) -> bool:
    if not path.is_file():
        return False
    n = path.name.lower()
    if path.suffix.lower() in INPUT_EXTS:
        return True
    return n.endswith(".o") or n.endswith(".obj")


def classify(path: Path) -> str:
    n = path.name.lower()
    if "hz7c" in n or "hz7cpp" in n or n in {"libhz7c.a", "libhz7cpp.a"}:
        return "7zip"
    if "hamsooni_res" in n or n.endswith("_res.o") or n.endswith(".res"):
        return "resources"
    return "rest"


def is_final_exe(out: str) -> bool:
    name = Path(out).name
    if not name.endswith(".exe"):
        return False
    if name in ("hamsooni-zip.exe", "hamsooni_zip.exe"):  # 새 cargo build-dir 은 .../out/hamsooni_zip.exe
        return True
    # cargo rustc 출력: deps/hamsooni_zip-<hash>.exe
    return name.startswith("hamsooni_zip-") and ".exe" in name and "test" not in name


def snapshot(args: list[str], kit: Path) -> None:
    for d in ("7zip", "rest", "resources", "libs"):
        (kit / d).mkdir(parents=True, exist_ok=True)
    used: dict[str, int] = {}
    mapping: dict[str, str] = {}
    dir_mapping: dict[str, str] = {}
    needed_libs: set[str] = set()
    for a in args:
        if a.startswith("-l:"):
            needed_libs.add(a[3:])
        elif a.startswith("-l") and not a.startswith("-lib") and not a.startswith("-loop"):
            n = a[2:]
            if n:
                needed_libs.update({
                    f"lib{n}.a", f"lib{n}.lib", f"{n}.lib", f"{n}.a",
                    f"lib{n}.dll.a", f"lib{n}.so",
                })

    def place(src: Path, bucket: str) -> str:
        key = str(src.resolve())
        if key in mapping:
            return mapping[key]
        base = src.name
        k = f"{bucket}/{base}"
        if k in used:
            used[k] += 1
            stem, ext = os.path.splitext(base)
            base = f"{stem}__{used[k]}{ext}"
            k = f"{bucket}/{base}"
        else:
            used[k] = 0
        dst = kit / bucket / base
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst)
        mapping[key] = k
        return k

    def place_dir(src: Path) -> str:
        key = str(src.resolve())
        if key in dir_mapping:
            return dir_mapping[key]
        name = src.name
        if name in {"out", "lib", "lib64", "libs"}:
            name = f"{src.parent.name}_{name}"
        rel = f"libs/{name}"
        if (kit / rel).exists():
            n = 2
            while (kit / f"{rel}__{n}").exists():
                n += 1
            rel = f"{rel}__{n}"
        dst = kit / rel
        dst.mkdir(parents=True, exist_ok=True)
        if src.is_dir():
            for f in src.iterdir():
                if not f.is_file():
                    continue
                name = f.name
                # gccshim 런타임은 통째로, 그 외 -L 는 실제로 참조된 .a/.lib 만
                keep = False
                if src.name == "gccshim" or src.resolve().name == "gccshim":
                    keep = f.suffix.lower() in {".a", ".lib"}
                elif name in needed_libs:
                    keep = True
                if keep:
                    shutil.copy2(f, dst / f.name)
        dir_mapping[key] = rel
        return rel

    def maybe_rewrite_wl(a: str) -> str:
        if not a.startswith("-Wl,"):
            return a
        parts = a.split(",")
        newp = [parts[0]]
        for comp in parts[1:]:
            p = Path(comp)
            if is_link_artifact(p):
                newp.append(place(p, classify(p)))
            else:
                newp.append(comp)
        return ",".join(newp)

    new_args: list[str] = []
    i = 0
    while i < len(args):
        a = args[i]
        if a == "-o" and i + 1 < len(args):
            new_args += ["-o", "hamsooni-zip.exe"]
            i += 2
            continue
        if a.startswith("-o") and len(a) > 2 and not a.startswith("-outgoing"):
            new_args.append("-ohamsooni-zip.exe")
            i += 1
            continue
        if a in ("-L", "-B", "--sysroot") and i + 1 < len(args):
            src = Path(args[i + 1])
            if a == "-L" and src.is_dir():
                new_args += [a, place_dir(src)]
            else:
                new_args += [a, args[i + 1]]
            i += 2
            continue
        if a.startswith("-L") and len(a) > 2:
            src = Path(a[2:])
            if src.is_dir():
                new_args.append("-L" + place_dir(src))
            else:
                new_args.append(a)
            i += 1
            continue
        if a.startswith("-Wl,"):
            new_args.append(maybe_rewrite_wl(a))
            i += 1
            continue
        if is_link_artifact(Path(a)) if not a.startswith("-") else False:
            p = Path(a)
            new_args.append(place(p, classify(p)))
            i += 1
            continue
        new_args.append(a)
        i += 1

    script = [
        "#!/usr/bin/env bash",
        "# Relink hamsooni-zip.exe with llvm-mingw (x86_64-w64-mingw32).",
        "# Replace 7zip/libhz7c.a and 7zip/libhz7cpp.a, then run this script.",
        "set -euo pipefail",
        'HERE=$(cd "$(dirname "$0")" && pwd)',
        'cd "$HERE"',
        'LINKER="${HZ_REAL_LINKER:-x86_64-w64-mingw32-gcc}"',
        "if ! command -v \"$LINKER\" >/dev/null 2>&1; then",
        '  echo "Need llvm-mingw linker: $LINKER" >&2',
        "  exit 1",
        "fi",
        "exec \"$LINKER\" \\",
    ]
    for j, a in enumerate(new_args):
        end = " \\" if j < len(new_args) - 1 else ""
        script.append(f"  {shlex.quote(a)}{end}")
    script.append("")
    (kit / "link.sh").write_text("\n".join(script), encoding="utf-8")
    os.chmod(kit / "link.sh", 0x1ED)  # 0o755
    (kit / "link-args.txt").write_text("\n".join(new_args) + "\n", encoding="utf-8")
    lines = ["# Relink kit contents (no Rust source)\n"]
    for bucket in ("7zip", "resources", "rest", "libs"):
        d = kit / bucket
        files = sorted(p for p in d.rglob("*") if p.is_file()) if d.is_dir() else []
        lines.append(f"[{bucket}] {len(files)} files\n")
        for f in files:
            rel = f.relative_to(d)
            lines.append(f"  {rel}\t{f.stat().st_size}\n")
    (kit / "CONTENTS.txt").write_text("".join(lines), encoding="utf-8")


def main() -> int:
    real = os.environ.get("HZ_REAL_LINKER", "x86_64-w64-mingw32-gcc")
    args = expand(sys.argv[1:])
    kit_env = os.environ.get("HZ_RELINK_KIT")
    logp = os.environ.get("HZ_RELINK_LOG")
    out = ""
    i = 0
    while i < len(args):
        if args[i] == "-o" and i + 1 < len(args):
            out = args[i + 1]
            break
        if args[i].startswith("-o") and len(args[i]) > 2:
            out = args[i][2:]
            break
        i += 1
    do_snap = bool(kit_env and is_final_exe(out))
    if logp:
        try:
            with Path(logp).open("a", encoding="utf-8") as f:
                f.write(f"out={out!r} snap={do_snap} argc={len(args)}\n")
        except OSError:
            pass
    if do_snap:
        snapshot(args, Path(kit_env))
    return subprocess.call([real] + args)


if __name__ == "__main__":
    sys.exit(main())
