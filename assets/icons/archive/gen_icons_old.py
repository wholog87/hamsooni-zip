#!/usr/bin/env python3
"""햄순이zip 아이콘 생성: 프로그램 ICO, 형식별 ICO, 앱 내부 로고 RGBA."""
from __future__ import annotations
import math
import os
import struct
import zlib
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont, ImageChops

HERE = Path(__file__).resolve().parent
PLAN = Path(os.environ.get("HZ_ICON_PLAN", HERE))
PREV = Path(os.environ.get("HZ_ICON_PREVIEWS", HERE / "previews"))
PREV.mkdir(parents=True, exist_ok=True)

SIZES = (16, 24, 32, 48, 64, 128, 256)
FONT = "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf"
FONT_VAR = "/usr/share/fonts/truetype/sand-box/google/Noto Sans/NotoSans-VariableFont_wdth,wght.ttf"

# 기획 색
GROUPS = {
    "zip": ("ZIP", (232, 176, 32), (48, 44, 40)),
    "7z": ("7Z", (47, 111, 224), (47, 111, 224)),
    "rar": ("RAR", (139, 92, 214), (139, 92, 214)),
    "iso": ("ISO", (138, 138, 142), (40, 40, 44)),
    "tar": ("TAR", (91, 175, 74), (40, 44, 36)),
    "": ("", (240, 138, 32), (240, 138, 32)),
    "arc": ("ARC", (44, 74, 140), (44, 74, 140)),
}

#  그룹은 공유. 라벨은 연결할 때 확장자마다 다른 ico 를 쓰려면 두 장을 만듦
LABELS = {
    "zip": "ZIP",
    "7z": "7Z",
    "rar": "RAR",
    "iso": "ISO",
    "tar": "TAR",
    "": "",
    "": "",
    "arc": "ARC",
}
#  는  와 같은 주황
GROUP_OF = {
    "zip": "zip", "7z": "7z", "rar": "rar", "iso": "iso", "tar": "tar",
    "": "", "": "", "arc": "arc",
}


def load_font(size: int) -> ImageFont.FreeTypeFont:
    try:
        return ImageFont.truetype(FONT, size=size)
    except OSError:
        return ImageFont.truetype(FONT_VAR, size=size)


def flood_alpha(im: Image.Image, tol: int = 28, corner_samples: int = 4) -> Image.Image:
    """모서리와 같은 밝은 배경을 투명하게. 가장자리는 살짝 페더."""
    im = im.convert("RGBA")
    px = im.load()
    w, h = im.size
    samples = [px[1, 1][:3], px[w - 2, 1][:3], px[1, h - 2][:3], px[w - 2, h - 2][:3],
               px[w // 2, 1][:3], px[1, h // 2][:3], px[w - 2, h // 2][:3], px[w // 2, h - 2][:3]]
    bg = tuple(sum(c[i] for c in samples) // len(samples) for i in range(3))
    # BFS from edges
    vis = [[False] * w for _ in range(h)]
    stack = []
    for x in range(w):
        stack.append((x, 0))
        stack.append((x, h - 1))
    for y in range(h):
        stack.append((0, y))
        stack.append((w - 1, y))
    def close(c):
        return abs(c[0] - bg[0]) + abs(c[1] - bg[1]) + abs(c[2] - bg[2]) <= tol * 3
    while stack:
        x, y = stack.pop()
        if x < 0 or y < 0 or x >= w or y >= h or vis[y][x]:
            continue
        r, g, b, a = px[x, y]
        if not close((r, g, b)):
            continue
        vis[y][x] = True
        dist = abs(r - bg[0]) + abs(g - bg[1]) + abs(b - bg[2])
        # 가까울수록 더 투명
        fade = max(0, min(255, int(255 * dist / (tol * 3 + 1))))
        px[x, y] = (r, g, b, fade)
        stack.extend(((x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)))
    return im


def tight_crop(im: Image.Image, pad_ratio: float = 0.04) -> Image.Image:
    a = im.getchannel("A")
    bbox = a.getbbox()
    if not bbox:
        return im
    l, t, r, b = bbox
    pad = int(max(im.size) * pad_ratio)
    l = max(0, l - pad)
    t = max(0, t - pad)
    r = min(im.size[0], r + pad)
    b = min(im.size[1], b + pad)
    # 정사각형으로
    side = max(r - l, b - t)
    cx, cy = (l + r) // 2, (t + b) // 2
    l, t = cx - side // 2, cy - side // 2
    r, b = l + side, t + side
    # 캔버스 밖으로 나가면 투명 패딩
    out = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    src = im.crop((max(0, l), max(0, t), min(im.size[0], r), min(im.size[1], b)))
    out.paste(src, (max(0, -l), max(0, -t)))
    return out


def extract_cards(path: Path, boxes):
    im = Image.open(path).convert("RGB")
    cards = []
    for box in boxes:
        cards.append(im.crop(box))
    return cards


def fit_square(im: Image.Image, size: int, simplify: bool = False) -> Image.Image:
    im = im.convert("RGBA")
    if simplify and size <= 24:
        # 작은 크기: 약간의 대비 후 축소
        im = im.filter(ImageFilter.UnsharpMask(radius=1.2, percent=120, threshold=2))
    resample = Image.Resampling.LANCZOS
    out = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    src = im.copy()
    src.thumbnail((size, size), resample)
    x = (size - src.size[0]) // 2
    y = (size - src.size[1]) // 2
    out.alpha_composite(src, (x, y))
    if size <= 32:
        out = out.filter(ImageFilter.UnsharpMask(radius=0.6, percent=80, threshold=1))
    return out


def save_ico(images: dict[int, Image.Image], dest: Path, sizes=SIZES):
    """PNG 프레임을 담은 다중 크기 ICO (Vista+). PIL 기본 저장은 첫 크기만 넣는 경우가 있어 직접 쓴다."""
    import io
    entries = []
    blobs = []
    for s in sizes:
        if s not in images:
            continue
        buf = io.BytesIO()
        images[s].convert("RGBA").save(buf, format="PNG")
        data = buf.getvalue()
        blobs.append(data)
        w = 0 if s >= 256 else s
        h = 0 if s >= 256 else s
        entries.append((w, h, len(data)))
    offset = 6 + 16 * len(entries)
    out = bytearray()
    out += struct.pack("<HHH", 0, 1, len(entries))
    for (w, h, sz) in entries:
        out += struct.pack("<BBBBHHII", w, h, 0, 0, 1, 32, sz, offset)
        offset += sz
    for blob in blobs:
        out += blob
    dest.write_bytes(out)


def save_rgba(im: Image.Image, dest: Path):
    dest.write_bytes(im.convert("RGBA").tobytes())


def shade(c, f):
    return tuple(max(0, min(255, int(x * f))) for x in c)


def lerp(a, b, t):
    return tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(len(a)))


# 작은 아이콘용 비트맵 글자 (대문자·숫자). 3x5 / 5x7.
_GLYPH_5 = {
    "A": ["01110","10001","10001","11111","10001","10001","10001"],
    "B": ["11110","10001","10001","11110","10001","10001","11110"],
    "C": ["01110","10001","10000","10000","10000","10001","01110"],
    "D": ["11110","10001","10001","10001","10001","10001","11110"],
    "E": ["11111","10000","10000","11110","10000","10000","11111"],
    "G": ["01110","10001","10000","10111","10001","10001","01110"],
    "I": ["11111","00100","00100","00100","00100","00100","11111"],
    "L": ["10000","10000","10000","10000","10000","10000","11111"],
    "O": ["01110","10001","10001","10001","10001","10001","01110"],
    "P": ["11110","10001","10001","11110","10000","10000","10000"],
    "R": ["11110","10001","10001","11110","10100","10010","10001"],
    "S": ["01111","10000","10000","01110","00001","00001","11110"],
    "T": ["11111","00100","00100","00100","00100","00100","00100"],
    "Z": ["11111","00001","00010","00100","01000","10000","11111"],
    "7": ["11111","00001","00010","00100","00100","00100","00100"],
    "2": ["01110","10001","00001","00010","00100","01000","11111"],
}
_GLYPH_3 = {
    "A": ["010","101","111","101","101"],
    "B": ["110","101","110","101","110"],
    "C": ["011","100","100","100","011"],
    "D": ["110","101","101","101","110"],
    "E": ["111","100","110","100","111"],
    "G": ["011","100","101","101","011"],
    "I": ["111","010","010","010","111"],
    "L": ["100","100","100","100","111"],
    "O": ["010","101","101","101","010"],
    "P": ["110","101","110","100","100"],
    "R": ["110","101","110","101","101"],
    "S": ["011","100","010","001","110"],
    "T": ["111","010","010","010","010"],
    "Z": ["111","001","010","100","111"],
    "7": ["111","001","010","010","010"],
    "2": ["110","001","010","100","111"],
}

def _glyph_size(glyphs: dict) -> tuple[int, int]:
    g = next(iter(glyphs.values()))
    return len(g[0]), len(g)

def pixel_text_size(text: str, glyphs: dict, scale: int, gap: int) -> tuple[int, int]:
    gw, gh = _glyph_size(glyphs)
    w = len(text) * gw * scale + max(0, len(text) - 1) * gap
    return w, gh * scale

def draw_pixel_text(im: Image.Image, xy: tuple[float, float], text: str, fill, glyphs: dict, scale: int = 1, gap: int = 1) -> None:
    """xy 는 텍스트 가운데."""
    d = ImageDraw.Draw(im)
    gw, gh = _glyph_size(glyphs)
    tw, th = pixel_text_size(text, glyphs, scale, gap)
    x0 = int(round(xy[0] - tw / 2))
    y0 = int(round(xy[1] - th / 2))
    x = x0
    for ch in text:
        rows = glyphs.get(ch, glyphs.get(ch.upper(), ["1"*gw]*gh))
        for r, row in enumerate(rows):
            for c, bit in enumerate(row):
                if bit != "1":
                    continue
                px, py = x + c * scale, y0 + r * scale
                d.rectangle((px, py, px + scale - 1, py + scale - 1), fill=fill)
        x += gw * scale + gap

def pick_pixel_font(text: str, max_w: int, max_h: int) -> tuple[dict, int, int] | None:
    """박스에 들어가는 가장 큰 픽셀 글꼴을 고른다."""
    candidates = []
    for glyphs, scales in ((_GLYPH_5, (2, 1)), (_GLYPH_3, (2, 1))):
        for sc in scales:
            for gap_use in (max(1, sc), 1, 0):
                if gap_use > sc:
                    continue
                tw, th = pixel_text_size(text, glyphs, sc, gap_use)
                if tw <= max_w and th <= max_h:
                    # 넓이·높이 곱 + 간격 가점(붙는 것보다는 틈이 있는 쪽)
                    candidates.append((tw * th * 10 + gap_use, glyphs, sc, gap_use))
    if not candidates:
        return None
    candidates.sort(reverse=True)
    _, glyphs, sc, gap = candidates[0]
    return glyphs, sc, gap


def draw_format_icon(label: str, color: tuple[int, int, int], text_color: tuple[int, int, int], size: int) -> Image.Image:
    """집 + 쳇바퀴 + 라벨. 16/24/32에서는 글자를 키우고, 바퀴가 글자를 가리지 않게 자리를 나눈다."""
    im = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    tiny = size <= 16
    compact = size <= 32  # 16·24·32: 글자 우선, 바퀴는 오른쪽 아래

    m = max(1, int(round(size * 0.04)))
    # 작은 크기에서는 바퀴 자리를 미리 비워 라벨과 겹치지 않게 한다.
    if tiny:
        wheel = False
        house_r = size - m
    elif compact:
        wheel = True
        house_r = size * (0.82 if size <= 24 else 0.70)
    else:
        wheel = True
        house_r = size * 0.72

    left = m
    bottom = size - m
    right = house_r
    roof_h = (bottom - m) * (0.36 if compact else 0.38)
    body_top = m + roof_h * 0.72
    body = (left + size * 0.02, body_top, right - size * 0.02, bottom)
    mid_x = (left + right) / 2

    roof_color = shade(color, 0.82)
    body_color = color
    body_dark = shade(color, 0.78)

    if size >= 32:
        d.rounded_rectangle((body[0] + size * 0.04, body[3] - size * 0.06, min(size - 1, right + size * 0.18), body[3] + size * 0.02),
                            radius=size * 0.04, fill=(0, 0, 0, 28))

    apex = (mid_x, m)
    roof = [(left, body_top + size * 0.04), apex, (right, body_top + size * 0.04)]
    d.polygon(roof, fill=roof_color)
    if size >= 32:
        d.line([apex, ((left + mid_x) / 2, body_top)], fill=lerp(roof_color, (255, 255, 255), 0.35), width=max(1, size // 64))

    rad = max(1, int(size * 0.04))
    d.rounded_rectangle(body, radius=rad, fill=body_color)
    if size >= 24:
        inset = (body[2] - body[0]) * 0.72
        d.rectangle((body[0] + inset, body[1] + 1, body[2] - 1, body[3] - 1), fill=body_dark)

    door_w = (body[2] - body[0]) * (0.28 if not tiny else 0.26)
    door_cx = mid_x
    door_bottom = body[3] - 1
    door_top = body[3] - (body[3] - body[1]) * 0.32
    door_box = [door_cx - door_w / 2, door_top, door_cx + door_w / 2, door_bottom]
    d.pieslice([door_box[0], door_top - (door_w * 0.15), door_box[2], door_top + (door_w * 1.1)], 180, 0, fill=shade(color, 0.55))
    d.rectangle((door_box[0], (door_top + door_bottom) / 2, door_box[2], door_bottom), fill=shade(color, 0.55))

    # 라벨: 집 몸체 안쪽에만, 바퀴와 최소 1px 틈
    text = label[:4]
    bw = body[2] - body[0]
    bh = body[3] - body[1]
    if tiny:
        lw, lh = bw * 0.96, bh * 0.78
        ly = body[1] + bh * 0.04
    elif compact:
        lw, lh = bw * 0.96, bh * 0.56
        ly = body[1] + bh * 0.05
    else:
        lw, lh = bw * 0.70, bh * 0.36
        ly = body[1] + bh * 0.12
    lx = mid_x - lw / 2
    # 바퀴와 세로로 겹칠 때만 라벨 너비를 줄인다 (아래쪽 바퀴는 글자를 가리지 않음)
    if wheel:
        wr_est = size * (0.14 if compact else 0.18)
        wx_est = size - m - wr_est * 0.95
        wy_est = size * (0.64 if compact else 0.50)
        wheel_left = wx_est - wr_est
        wheel_top = wy_est - wr_est
        gap = max(1, int(round(size * 0.03)))
        if ly + lh > wheel_top - gap and lx + lw > wheel_left - gap:
            lw = max(4, wheel_left - gap - lx)
    label_box = [lx, ly, lx + lw, ly + lh]
    d.rounded_rectangle(label_box, radius=max(1, int(size * 0.04)), fill=(255, 255, 255, 255))

    cx = (label_box[0] + label_box[2]) / 2
    cy = (label_box[1] + label_box[3]) / 2
    # 16/24px 는 비트맵 글자로 또렷하게. 그 이상은 외곽선 글꼴.
    used_pixel = False
    if size <= 24:
        picked = pick_pixel_font(text, max(1, int(lw) - 1), max(1, int(lh) - 1))
        if picked:
            glyphs, sc, gap = picked
            draw_pixel_text(im, (cx, cy), text, text_color, glyphs, sc, gap)
            used_pixel = True
    if not used_pixel:
        max_fs = max(5, int(lh * (0.95 if compact else 0.86)))
        font = load_font(5)
        for fs in range(max_fs, 3, -1):
            font = load_font(fs)
            bb = d.textbbox((0, 0), text, font=font, anchor="lt")
            tw, th = bb[2] - bb[0], bb[3] - bb[1]
            pad = 0.96 if tiny else (0.92 if compact else 0.88)
            if tw <= lw * pad and th <= lh * pad:
                break
        d.text((cx, cy), text, font=font, fill=text_color, anchor="mm")

    if wheel:
        wr = size * (0.14 if compact else 0.18)
        wx = size - m - wr * 0.95
        # 라벨보다 아래·오른쪽으로, 집 옆 아래
        wy = size * (0.64 if compact else 0.50)
        # 라벨과 겹치면 더 내린다
        label_bottom = ly + lh
        if wy - wr < label_bottom + 1:
            wy = min(size - m - wr * 0.85, label_bottom + wr * 0.85)
        stand_c = shade(color, 0.9)
        sy = wy + wr * 0.75
        d.polygon([(wx - wr * 0.55, size - m), (wx - wr * 0.25, sy), (wx + wr * 0.25, sy), (wx + wr * 0.55, size - m)], fill=stand_c)
        d.rectangle((wx - max(1, size * 0.015), wy, wx + max(1, size * 0.015), size - m), fill=stand_c)
        width = max(1, int(size * (0.045 if not compact else 0.07)))
        bbox = [wx - wr, wy - wr, wx + wr, wy + wr]
        d.ellipse(bbox, outline=color, width=width)
        if not compact:
            d.ellipse([wx - wr * 0.78, wy - wr * 0.78, wx + wr * 0.78, wy + wr * 0.78], outline=shade(color, 0.75), width=max(1, width - 1))
            for i in range(6):
                ang = math.radians(i * 30)
                d.line([(wx + math.cos(ang) * wr * 0.2, wy + math.sin(ang) * wr * 0.2),
                        (wx + math.cos(ang) * wr * 0.72, wy + math.sin(ang) * wr * 0.72)],
                       fill=shade(color, 0.85), width=max(1, size // 64))
        else:
            d.line([(wx, wy - wr * 0.50), (wx, wy + wr * 0.50)], fill=shade(color, 0.85), width=max(1, size // 16))
            d.line([(wx - wr * 0.50, wy), (wx + wr * 0.50, wy)], fill=shade(color, 0.85), width=max(1, size // 16))
        hr = max(1, wr * 0.14)
        d.ellipse([wx - hr, wy - hr, wx + hr, wy + hr], fill=shade(color, 0.7))

    return im



def make_app_and_logo():
    src = Image.open(PLAN / "app-icon-1-and-inner-3.jpg").convert("RGB")
    # 실측: 세 카드
    cards = {
        "app": (37, 151, 436, 557),
        "mid": (445, 151, 842, 557),
        "logo": (862, 151, 1248, 557),
    }
    app = tight_crop(flood_alpha(src.crop(cards["app"]), tol=26), pad_ratio=0.03)
    # 로고: 분홍 타일 자체. 바깥 회색만 제거, 타일 모서리 유지
    logo_card = src.crop(cards["logo"])
    logo = tight_crop(flood_alpha(logo_card, tol=22), pad_ratio=0.0)
    # 로고는 약간 안쪽만 남겨 둥근 사각형이 잘리지 않게
    return app, logo


def main():
    app, logo = make_app_and_logo()
    app.save(HERE / "app_master.png")
    logo.save(HERE / "logo_master.png")
    app.save(PREV / "app_master.png")
    logo.save(PREV / "logo_master.png")

    app_sizes = {s: fit_square(app, s, simplify=s <= 24) for s in SIZES}
    save_ico(app_sizes, HERE / "app.ico")
    for s in (32, 64, 128, 256):
        app_sizes[s].save(HERE / f"app{s}.png")
        save_rgba(app_sizes[s], HERE / f"app{s}.rgba")
    # 로고: 내부 UI 용 (타일 포함)
    logo_sizes = {s: fit_square(logo, s) for s in (16, 32, 64, 128, 256)}
    for s, im in logo_sizes.items():
        im.save(HERE / f"logo{s}.png")
        save_rgba(im, HERE / f"logo{s}.rgba")

    # 형식별
    #  는 주황 +  라벨,  는 같은 색 + 
    color_of = {k: GROUPS[GROUP_OF[k]][1] for k in LABELS}
    text_of = {k: GROUPS[GROUP_OF[k]][2] for k in LABELS}
    #  라벨은 주황 글씨(시안),  는 어두운 글씨로도 읽히게 주황 배경 + 흰색/검정
    text_of[""] = (240, 138, 32)
    text_of[""] = (240, 138, 32)

    format_sheet_imgs = []
    for key, label in LABELS.items():
        color, tcol = color_of[key], text_of[key]
        sizes = {s: draw_format_icon(label, color, tcol, s) for s in SIZES}
        save_ico(sizes, HERE / f"fmt-{key}.ico")
        sizes[128].save(HERE / f"fmt-{key}-128.png")
        format_sheet_imgs.append((label, sizes))

    # 미리보기 모음
    # 프로그램 아이콘 크기별
    gap, pad = 16, 24
    # on light and checker
    def sheet_app():
        col_w = [max(s, 40) for s in SIZES]
        w = pad * 2 + sum(col_w) + gap * (len(SIZES) - 1)
        h = pad * 3 + 256 + 24
        bg = Image.new("RGBA", (w, h), (245, 245, 247, 255))
        d = ImageDraw.Draw(bg)
        font = load_font(14)
        x = pad
        y = pad
        for s, cw in zip(SIZES, col_w):
            bg.alpha_composite(app_sizes[s], (x + (cw - s) // 2, y + (256 - s)))
            d.text((x, y + 256 + 4), f"{s}px", font=font, fill=(80, 80, 88))
            x += cw + gap
        bg.convert("RGB").save(PREV / "app-icon-sizes.png")
    sheet_app()

    def sheet_formats():
        cols = 8
        cell = 160
        w = pad * 2 + cols * cell
        h = pad * 2 + 2 * cell + 40
        bg = Image.new("RGBA", (w, h), (245, 245, 247, 255))
        d = ImageDraw.Draw(bg)
        font = load_font(16)
        for i, (label, sizes) in enumerate(format_sheet_imgs):
            x = pad + (i % cols) * cell
            y = pad + (i // cols) * (cell + 20)
            icon = sizes[128]
            bg.alpha_composite(icon, (x + (cell - 128) // 2, y))
            tw = d.textbbox((0, 0), label, font=font)
            d.text((x + (cell - (tw[2] - tw[0])) // 2, y + 130), label, font=font, fill=(50, 50, 56))
        bg.convert("RGB").save(PREV / "format-icons-sheet.png")
    sheet_formats()

    # 로고 크기
    w = pad * 2 + 256 + 128 + 64 + 32 + gap * 3
    h = pad * 2 + 256 + 20
    bg = Image.new("RGBA", (w, h), (245, 245, 247, 255))
    x = pad
    for s in (256, 128, 64, 32):
        bg.alpha_composite(logo_sizes[s], (x, pad + (256 - s)))
        x += s + gap
    bg.convert("RGB").save(PREV / "logo-sizes.png")

    print("wrote", HERE)
    for p in sorted(HERE.iterdir()):
        if p.is_file() and p.suffix in {".ico", ".png", ".rgba"}:
            print(f"  {p.name:24s} {p.stat().st_size:8d}")


if __name__ == "__main__":
    main()
