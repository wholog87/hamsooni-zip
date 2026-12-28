#!/usr/bin/env python3
"""스토어 초안에서 '> 이 부분이 왜 필요한지:' 요약 줄을 빼 최종본을 만듭니다.

쓰는 법:
  python3 tools/store/strip-draft-notes.py
  python3 tools/store/strip-draft-notes.py docs/store/스토어-설명.ko.md -o /tmp/out.md
  python3 tools/store/strip-draft-notes.py --in-dir docs/store --out-dir docs/store/final

표시가 있는 인용 줄만 뺍니다. 본문은 그대로 둡니다.
"""
from __future__ import annotations

import argparse
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MARK = "> 이 부분이 왜 필요한지:"
DEFAULT_DIR = ROOT / "docs" / "store"


def is_note_start(line: str) -> bool:
    s = line.strip()
    return s == MARK or s.startswith(MARK)


def is_blockquote(line: str) -> bool:
    t = line.lstrip()
    return t.startswith(">")


def strip_notes(text: str) -> str:
    lines = text.splitlines()
    out: list[str] = []
    i = 0
    n = len(lines)
    while i < n:
        if is_note_start(lines[i]):
            i += 1
            while i < n and is_blockquote(lines[i]):
                i += 1
            # 요약 뒤에 생긴 빈 줄 한 개는 같이 접어, 제목과 본문 사이 공백이 두 줄이 되지 않게 합니다.
            if i < n and lines[i].strip() == "" and out and out[-1].strip() == "":
                i += 1
            continue
        out.append(lines[i])
        i += 1
    body = "\n".join(out)
    if body and not body.endswith("\n"):
        body += "\n"
    # 맨 위나 중간에 빈 줄이 세 줄 이상 이어지면 두 줄로만 줄입니다.
    while "\n\n\n\n" in body:
        body = body.replace("\n\n\n\n", "\n\n\n")
    return body


def process_file(src: Path, dest: Path) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text(strip_notes(src.read_text(encoding="utf-8")), encoding="utf-8")


def main(argv: list[str]) -> int:
    p = argparse.ArgumentParser(description="초안용 '이 부분이 왜 필요한지' 요약을 뺍니다.")
    p.add_argument("paths", nargs="*", type=Path, help="입력 마크다운. 없으면 --in-dir")
    p.add_argument("-o", "--output", type=Path, help="파일 하나일 때의 출력 경로")
    p.add_argument("--in-dir", type=Path, default=None)
    p.add_argument("--out-dir", type=Path, default=None)
    args = p.parse_args(argv)

    if args.paths:
        if args.output and len(args.paths) != 1:
            print("파일 여러 개에는 -o 대신 --out-dir 을 쓰세요.", file=sys.stderr)
            return 2
        for src in args.paths:
            dest = args.output if args.output else (args.out_dir / src.name if args.out_dir else Path(str(src) + ".final.md"))
            if args.out_dir and not args.output:
                dest = args.out_dir / src.name
            process_file(src, dest)
            print(f"{src} -> {dest}")
        return 0

    in_dir = args.in_dir or DEFAULT_DIR
    out_dir = args.out_dir or (in_dir / "final")
    files = sorted(in_dir.glob("*.md"))
    if not files:
        print(f"마크다운이 없습니다: {in_dir}", file=sys.stderr)
        return 1
    for src in files:
        process_file(src, out_dir / src.name)
        print(f"{src} -> {out_dir / src.name}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
