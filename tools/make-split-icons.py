#!/usr/bin/env python3
"""기존 형식별 집 아이콘에 작은 1/n 뱃지를 그려 분할 조각용 ICO 를 만든다."""
from __future__ import annotations
import sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parents[1] / "assets" / "icons"
sys.path.insert(0, str(HERE))
from gen_icons import SIZES, LABELS, GROUPS, GROUP_OF, draw_format_icon, save_ico, load_font, shade

# zip / 7z / rar / arc 만 (001 등 일반 분할은 arc)
KEYS = ("zip", "7z", "rar", "arc")


def add_badge(im: Image.Image, size: int) -> Image.Image:
    im = im.copy()
    d = ImageDraw.Draw(im)
    text = "1/n"
    if size <= 24:
        bw, bh = max(10, int(size * 0.62)), max(6, int(size * 0.38))
        fs = max(4, size // 4)
    elif size <= 48:
        bw, bh = int(size * 0.48), int(size * 0.28)
        fs = max(6, size // 5)
    else:
        bw, bh = int(size * 0.40), int(size * 0.22)
        fs = max(8, size // 6)
    pad = max(1, size // 32)
    x1, y1 = size - pad, size - pad
    x0, y0 = x1 - bw, y1 - bh
    bg = (30, 24, 40, 240)
    d.rounded_rectangle((x0, y0, x1, y1), radius=max(1, size // 20), fill=bg)
    try:
        font = load_font(fs)
        d.text(((x0 + x1) / 2, (y0 + y1) / 2 - 0.5), text, font=font, fill=(255, 255, 255, 255), anchor="mm")
    except Exception:
        d.text((x0 + 1, y0), text, fill=(255, 255, 255, 255))
    return im


def main() -> None:
    color_of = {k: GROUPS[GROUP_OF[k]][1] for k in KEYS}
    text_of = {k: GROUPS[GROUP_OF[k]][2] for k in KEYS}
    for key in KEYS:
        label = LABELS[key]
        color, tcol = color_of[key], text_of[key]
        sizes = {s: add_badge(draw_format_icon(label, color, tcol, s), s) for s in SIZES}
        dest = HERE / f"fmt-split-{key}.ico"
        save_ico(sizes, dest)
        sizes[128].save(HERE / f"fmt-split-{key}-128.png")
        print("wrote", dest, dest.stat().st_size)


if __name__ == "__main__":
    main()
