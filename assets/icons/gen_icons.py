#!/usr/bin/env python3
"""햄순이zip 아이콘 생성 (2026-11-15).

- 프로그램 아이콘(app.ico, 창·작업 표시줄, 바로가기)과 앱 안쪽 로고: 분홍 심플 로고 `logo_master.png` 그대로.
- 형식별 아이콘(fmt-*.ico, 파일 연결용): 심플 로고와 같은 둥근 타일에 형식 색, 위쪽에 굵은 흰 확장자
  (Noto Sans Black), 아래에 흰 집과 햄스터. 16·24px 에서는 글자를 빼고 집만 크게.
- 분할 조각(fmt-split-*.ico)은 같은 형식 색에 오른쪽 아래 작은 1/n 표시.
- 예전 햄스터 집 그림(app_master.png 와 그 파생)은 `archive/` 에 보관만 하고 쓰지 않음.

실행: python3 assets/icons/gen_icons.py  (Pillow, numpy 필요)
"""
from __future__ import annotations

import io
import os
import struct
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
LOGO = HERE / "logo_master.png"
FONT = "/usr/share/fonts/truetype/sand-box/google/Noto Sans/NotoSans-VariableFont_wdth,wght.ttf"
SIZES = (16, 24, 32, 48, 64, 128, 256)
M = 512  # 작업 캔버스

# 확정 색 (RGB). arc/분할은 기존 형식 색을 따르고 arc 는 차분한 갈색.
FORMATS = {
    "zip": ("ZIP", (245, 160, 170)),
    "7z": ("7Z", (120, 170, 235)),
    "rar": ("RAR", (176, 132, 220)),
    "": ("", (250, 180, 110)),
    "": ("", (236, 196, 80)),
    "tar": ("TAR", (150, 190, 140)),
    "gz": ("GZ", (110, 195, 190)),
    "iso": ("ISO", (150, 160, 180)),
    "xz": ("XZ", (230, 140, 190)),
    "zst": ("ZST", (130, 150, 210)),
    "arc": ("ARC", (190, 150, 120)),
    "split-zip": ("ZIP", (245, 160, 170)),
    "split-7z": ("7Z", (120, 170, 235)),
    "split-rar": ("RAR", (176, 132, 220)),
    "split-arc": ("ARC", (190, 150, 120)),
}

# 타일·집 배치 (승인된 시안 512px 기준 실측)
TILE = (20, 20, 492, 492)
RADIUS = 104
HOUSE_BOX = (122, 161, 388, 440)  # 글자가 있을 때 집 자리
TEXT_TOP, TEXT_CAP, TEXT_MAXW = 55, 73, 330


def house_mask() -> Image.Image:
    """심플 로고에서 흰 집+햄스터만 알파 마스크로 뽑는다 (눈·입·문 안쪽은 타일 색이 비치게)."""
    a = np.asarray(Image.open(LOGO).convert("RGBA")).astype(np.float32)
    m = a[..., :3].min(axis=2)
    alpha = np.clip((m - 185.0) / (235.0 - 185.0), 0, 1) * (a[..., 3] / 255.0)
    # 집 둘레만 (타일 가장자리 하이라이트 제외)
    keep = np.zeros_like(alpha)
    keep[66:330, 68:322] = 1
    alpha *= keep
    mask = Image.fromarray((alpha * 255).astype(np.uint8), "L")
    return mask.crop(mask.getbbox())


def font_for(text: str) -> ImageFont.FreeTypeFont:
    size = 100
    while True:
        f = ImageFont.truetype(FONT, size)
        try:
            f.set_variation_by_name("Black")
        except Exception:
            pass
        l, t, r, b = f.getbbox(text)
        hb = f.getbbox("H")
        cap = hb[3] - hb[1]
        if (cap <= TEXT_CAP and r - l <= TEXT_MAXW) or size < 20:
            return f
        size -= 2


def tile(color) -> Image.Image:
    im = Image.new("RGBA", (M, M), (0, 0, 0, 0))
    ImageDraw.Draw(im).rounded_rectangle(TILE, RADIUS, fill=color + (255,))
    return im


def paste_house(im: Image.Image, mask: Image.Image, box) -> None:
    x0, y0, x1, y1 = box
    w, h = mask.size
    s = min((x1 - x0) / w, (y1 - y0) / h)
    mm = mask.resize((round(w * s), round(h * s)), Image.LANCZOS)
    x = x0 + ((x1 - x0) - mm.width) // 2
    y = y0 + ((y1 - y0) - mm.height) // 2
    white = Image.new("RGBA", mm.size, (255, 255, 255, 255))
    im.paste(white, (x, y), mm)


def split_mark(im: Image.Image, color) -> None:
    d = ImageDraw.Draw(im)
    box = (300, 352, 486, 470)
    d.rounded_rectangle(box, 40, fill=(255, 255, 255, 255), outline=color + (255,), width=10)
    f = ImageFont.truetype(FONT, 76)
    try:
        f.set_variation_by_name("Black")
    except Exception:
        pass
    cx, cy = (box[0] + box[2]) / 2, (box[1] + box[3]) / 2
    d.text((cx, cy), "1/n", font=f, fill=tuple(int(c * 0.75) for c in color) + (255,), anchor="mm")


def draw_format(key: str, mask: Image.Image, with_text: bool) -> Image.Image:
    label, color = FORMATS[key]
    im = tile(color)
    if with_text:
        f = font_for(label)
        cap = -f.getbbox("H", anchor="ls")[1]
        d = ImageDraw.Draw(im)
        d.text((M / 2, TEXT_TOP + cap), label, font=f, fill=(255, 255, 255, 255), anchor="ms")
        paste_house(im, mask, HOUSE_BOX)
    else:
        paste_house(im, mask, (86, 78, 426, 448))
    if key.startswith("split-"):
        split_mark(im, color)
    return im


def save_ico(images: dict[int, Image.Image], dest: Path) -> None:
    """PNG 프레임 다중 크기 ICO (Vista+)."""
    entries, blobs = [], []
    for s in SIZES:
        buf = io.BytesIO()
        images[s].convert("RGBA").save(buf, format="PNG")
        blobs.append(buf.getvalue())
        entries.append((0 if s >= 256 else s, len(blobs[-1])))
    out = bytearray(struct.pack("<HHH", 0, 1, len(entries)))
    off = 6 + 16 * len(entries)
    for w, sz in entries:
        out += struct.pack("<BBBBHHII", w, w, 0, 0, 1, 32, sz, off)
        off += sz
    for b in blobs:
        out += b
    dest.write_bytes(out)


def save_rgba(im: Image.Image, dest: Path) -> None:
    dest.write_bytes(im.convert("RGBA").tobytes())


def square(im: Image.Image) -> Image.Image:
    n = max(im.size)
    bg = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    bg.paste(im, ((n - im.width) // 2, (n - im.height) // 2))
    return bg


def main() -> None:
    logo = square(Image.open(LOGO).convert("RGBA"))
    # 프로그램 아이콘 = 분홍 심플 로고
    app = {s: logo.resize((s, s), Image.LANCZOS) for s in SIZES}
    save_ico(app, HERE / "app.ico")
    for s in (32, 64, 128, 256):
        app[s].save(HERE / f"app{s}.png")
    save_rgba(app[128], HERE / "app128.rgba")
    for s in (16, 32, 64, 128, 256):
        app[s].save(HERE / f"logo{s}.png")
    save_rgba(app[32], HERE / "logo32.rgba")
    save_rgba(app[128], HERE / "logo128.rgba")

    mask = house_mask()
    sheet_items = []
    for key in FORMATS:
        big = draw_format(key, mask, True)
        small = draw_format(key, mask, False)
        frames = {s: (big if s >= 32 else small).resize((s, s), Image.LANCZOS) for s in SIZES}
        save_ico(frames, HERE / f"fmt-{key}.ico")
        frames[128].save(HERE / f"fmt-{key}-128.png")
        sheet_items.append(frames)

    # 확인용 시트 (git 에는 넣지 않음)
    cols = 5
    rows = (len(sheet_items) + cols - 1) // cols
    sheet = Image.new("RGBA", (cols * 190 + 20, rows * 230 + 20), (255, 255, 255, 255))
    for i, fr in enumerate(sheet_items):
        x, y = 20 + (i % cols) * 190, 20 + (i // cols) * 230
        sheet.alpha_composite(fr[128], (x, y))
        sheet.alpha_composite(fr[48], (x, y + 140))
        sheet.alpha_composite(fr[32], (x + 60, y + 148))
        sheet.alpha_composite(fr[16], (x + 104, y + 156))
    prev = Path(os.environ.get("HZ_ICON_PREVIEWS", HERE / "previews"))
    prev.mkdir(parents=True, exist_ok=True)
    sheet.convert("RGB").save(prev / "fmt-sheet-20261115.png")


if __name__ == "__main__":
    main()
