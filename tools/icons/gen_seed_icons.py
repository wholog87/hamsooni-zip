#!/usr/bin/env python3
"""Hamsooni Zip format icons (MIT, same licence as the app — drawn entirely by this script) — concept A (single pastel sunflower seed + badge).

Writes only into this script's directory. Does not touch the app repository.

- Seed: sunflower-seed silhouette — pointed (slightly asymmetric) tip, rounded wider bottom, slim almond/teardrop, stripes that taper into the tip.
- Badge: top-right rounded chip, bold white format text on a deeper shade of the
  seed's format colour. Width follows the label. Stays inside the canvas.
- Small sizes: 16 / 20 / 24 px are hand-pixelled (not downscaled): a solid
  pointed seed, crisp 1 px outline, no antialias fringe, and a crisp 2×2
  format dot (two stacked dots for split volumes, no bottom chip). 32 px
  stays a soft-shaded seed with a colour dot and no text. 48 px and up
  always show the badge text.
- A subtle light rim keeps mid/dark seeds (ISO, ZST, …) from sinking on a
  dark Explorer background.
- Split formats (fmt-split-*): at 16 and 24 px, two colour dots at the bottom-left
  (same style as the format colour dot); at 32 px a compact white chip; at 48+
  a "1/n" chip at the lower right.
- Format colours keep each hue family but are spaced in lightness so pairs
  that collapse under red-green or blue-yellow colour blindness stay distinct.
"""
from __future__ import annotations

import io
import math
import struct
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = Path(__file__).resolve().parent
SRC = HERE / "_src"
HAMSTER_SRC = SRC / "hamster_search_src.jpg"

import os
FONT_PATH = os.environ.get("HZ_ICON_FONT", "/usr/share/fonts/truetype/sand-box/google/Nunito/Nunito-VariableFont_wght.ttf")  # Nunito (SIL OFL 1.1)
# Same size set as assets/icons/gen_icons.py
SIZES = (16, 24, 32, 48, 64, 128, 256)

# Hue families stay the same; lightness is spread so confusable pairs
# (ZIP/, TAR/GZ, , ZIP/XZ, 7Z/ZST) stay distinct under
# protanopia / deuteranopia / tritanopia. Values are sRGB 0–255.
FORMATS = {
    "zip": ("ZIP", (245, 160, 170)),   # light pink
    "7z": ("7Z", (120, 170, 235)),     # light blue
    "rar": ("RAR", (176, 132, 220)),   # light purple
    "": ("", (250, 180, 110)),   # light orange
    "": ("", (236, 196, 80)),    # light yellow
    "tar": ("TAR", (150, 190, 140)),   # light green
    "gz": ("GZ", (110, 195, 190)),     # light mint/teal
    "iso": ("ISO", (150, 160, 180)),   # light grey
    "xz": ("XZ", (230, 140, 190)),     # light pink-magenta
    "zst": ("ZST", (130, 150, 210)),   # light periwinkle
    "arc": ("ARC", (190, 150, 120)),   # light brown
    "split-zip": ("ZIP", (245, 160, 170)),
    "split-7z": ("7Z", (120, 170, 235)),
    "split-rar": ("RAR", (176, 132, 220)),
    "split-arc": ("ARC", (190, 150, 120)),
}

# Pairs that needed a lightness gap (for reports and the CVD preview).
CVD_PAIRS = (
    ("zip", ""),
    ("tar", "gz"),
    ("", ""),
    ("zip", "xz"),
    ("7z", "zst"),
)


# ---------------------------------------------------------------------------
# Colour helpers
# ---------------------------------------------------------------------------

def _lerp(a, b, t):
    t = np.clip(t, 0.0, 1.0)
    return a + (b - a) * t


def mix_rgb(c, other, t):
    t = float(np.clip(t, 0.0, 1.0))
    return tuple(int(round(c[i] * (1.0 - t) + other[i] * t)) for i in range(3))


def lighten(c, t):
    return mix_rgb(c, (255, 255, 255), t)


def darken(c, t):
    return mix_rgb(c, (0, 0, 0), t)


def saturate(c, amount):
    """amount > 0 saturates, < 0 desaturates. Operates in simple luma space."""
    r, g, b = (x / 255.0 for x in c)
    luma = 0.2126 * r + 0.7152 * g + 0.0722 * b
    r = luma + (r - luma) * (1.0 + amount)
    g = luma + (g - luma) * (1.0 + amount)
    b = luma + (b - luma) * (1.0 + amount)
    return tuple(int(round(np.clip(v, 0, 1) * 255)) for v in (r, g, b))


def _lin(v):
    v = v / 255.0
    return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4


def rel_lum(c):
    r, g, b = (_lin(c[0]), _lin(c[1]), _lin(c[2]))
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast_ratio(c1, c2):
    l1, l2 = rel_lum(c1), rel_lum(c2)
    hi, lo = (l1, l2) if l1 >= l2 else (l2, l1)
    return (hi + 0.05) / (lo + 0.05)


def L_star(c):
    """CIE L* (0–100) from sRGB, D65. The number we use for lightness gaps."""
    y = rel_lum(c)
    f = y ** (1.0 / 3.0) if y > 0.008856 else (7.787 * y + 16.0 / 116.0)
    return 116.0 * f - 16.0



def srgb_to_lab(c):
    """sRGB 0–255 → CIE L*a*b* (D65)."""
    r, g, b = _lin(c[0]), _lin(c[1]), _lin(c[2])
    x = r * 0.4124564 + g * 0.3575761 + b * 0.1804375
    y = r * 0.2126729 + g * 0.7151522 + b * 0.0721750
    z = r * 0.0193339 + g * 0.1191920 + b * 0.9503041
    xn, yn, zn = 0.95047, 1.00000, 1.08883

    def f(t):
        return t ** (1.0 / 3.0) if t > 0.008856 else (7.787 * t + 16.0 / 116.0)

    fx, fy, fz = f(x / xn), f(y / yn), f(z / zn)
    return 116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)


def ciede2000(c1, c2):
    """CIEDE2000 ΔE between two sRGB triples."""
    L1, a1, b1 = srgb_to_lab(c1)
    L2, a2, b2 = srgb_to_lab(c2)
    C1 = math.sqrt(a1 * a1 + b1 * b1)
    C2 = math.sqrt(a2 * a2 + b2 * b2)
    Cbar = (C1 + C2) / 2.0
    G = 0.5 * (1.0 - math.sqrt((Cbar ** 7) / (Cbar ** 7 + 25.0 ** 7)))
    a1p, a2p = (1.0 + G) * a1, (1.0 + G) * a2
    C1p = math.sqrt(a1p * a1p + b1 * b1)
    C2p = math.sqrt(a2p * a2p + b2 * b2)

    def ah(ap, bb):
        if ap == 0.0 and bb == 0.0:
            return 0.0
        h = math.degrees(math.atan2(bb, ap))
        return h if h >= 0.0 else h + 360.0

    h1p, h2p = ah(a1p, b1), ah(a2p, b2)
    dLp, dCp = L2 - L1, C2p - C1p
    dhp = 0.0
    if C1p * C2p != 0.0:
        dh = h2p - h1p
        if dh > 180.0:
            dh -= 360.0
        elif dh < -180.0:
            dh += 360.0
        dhp = dh
    dHp = 2.0 * math.sqrt(C1p * C2p) * math.sin(math.radians(dhp) / 2.0)
    Lbar, Cbarp = (L1 + L2) / 2.0, (C1p + C2p) / 2.0
    if C1p * C2p == 0.0:
        hbarp = h1p + h2p
    else:
        hd = abs(h1p - h2p)
        if hd <= 180.0:
            hbarp = (h1p + h2p) / 2.0
        elif (h1p + h2p) < 360.0:
            hbarp = (h1p + h2p + 360.0) / 2.0
        else:
            hbarp = (h1p + h2p - 360.0) / 2.0
    T = (
        1.0
        - 0.17 * math.cos(math.radians(hbarp - 30.0))
        + 0.24 * math.cos(math.radians(2.0 * hbarp))
        + 0.32 * math.cos(math.radians(3.0 * hbarp + 6.0))
        - 0.20 * math.cos(math.radians(4.0 * hbarp - 63.0))
    )
    dth = 30.0 * math.exp(-(((hbarp - 275.0) / 25.0) ** 2))
    RC = 2.0 * math.sqrt((Cbarp ** 7) / (Cbarp ** 7 + 25.0 ** 7))
    SL = 1.0 + (0.015 * (Lbar - 50.0) ** 2) / math.sqrt(20.0 + (Lbar - 50.0) ** 2)
    SC = 1.0 + 0.045 * Cbarp
    SH = 1.0 + 0.015 * Cbarp * T
    RT = -math.sin(math.radians(2.0 * dth)) * RC
    return math.sqrt(
        (dLp / SL) ** 2 + (dCp / SC) ** 2 + (dHp / SH) ** 2 + RT * (dCp / SC) * (dHp / SH)
    )


def unique_format_keys():
    return [k for k in FORMATS if not k.startswith("split-")]


def all_cvd_pair_rows():
    """All C(11,2)=55 unique format pairs, scored under normal + 3 Machado simulations."""
    keys = unique_format_keys()
    modes = ((None, "normal"), ("protan", "protan"), ("deutan", "deutan"), ("tritan", "tritan"))
    priority = {"zip", "7z", "rar"}
    rows = []
    for i, a in enumerate(keys):
        for b in keys[i + 1 :]:
            rec = {"a": a, "b": b, "pair": f"{a}/{b}", "priority": a in priority or b in priority}
            worst_e, worst_m = 1e9, "normal"
            for kind, name in modes:
                ca = cvd_srgb(FORMATS[a][1], kind) if kind else FORMATS[a][1]
                cb = cvd_srgb(FORMATS[b][1], kind) if kind else FORMATS[b][1]
                dE = ciede2000(ca, cb)
                dL = abs(L_star(ca) - L_star(cb))
                rec[f"dE_{name}"] = dE
                rec[f"dL_{name}"] = dL
                if dE < worst_e:
                    worst_e, worst_m = dE, name
            rec["worst_dE"] = worst_e
            rec["worst_mode"] = worst_m
            rows.append(rec)
    rows.sort(key=lambda r: r["worst_dE"])
    return rows


def format_cvd_report(rows=None, topn=12):
    """Plain-text report of L* values and the worst remaining pairs."""
    if rows is None:
        rows = all_cvd_pair_rows()
    lines = ["Lightness (CIE L*) of format swatches:"]
    for key in unique_format_keys():
        col = FORMATS[key][1]
        lines.append(f"  {key:4s}  {col}  L*={L_star(col):5.1f}")
    lines.append("Worst remaining pairs (min CIEDE2000 across normal + protan/deutan/tritan):")
    lines.append(
        f"  {'pair':16s} {'prio':4s} {'mode':7s} {'dE':>6s}  "
        f"{'dE_n':>5s} {'dE_p':>5s} {'dE_d':>5s} {'dE_t':>5s}  "
        f"{'dL_n':>5s} {'dL_p':>5s} {'dL_d':>5s} {'dL_t':>5s}"
    )
    for r in rows[:topn]:
        lines.append(
            f"  {r['pair']:16s} {'Y' if r['priority'] else ' ':4s} {r['worst_mode']:7s} {r['worst_dE']:6.1f}  "
            f"{r['dE_normal']:5.1f} {r['dE_protan']:5.1f} {r['dE_deutan']:5.1f} {r['dE_tritan']:5.1f}  "
            f"{r['dL_normal']:5.1f} {r['dL_protan']:5.1f} {r['dL_deutan']:5.1f} {r['dL_tritan']:5.1f}"
        )
    return "\n".join(lines)


# Machado, Oliveira & Fernandes 2009, linear-RGB matrices for dichromacy.
_MACHADO = {
    "protan": (
        (0.152286, 1.052583, -0.204868),
        (0.114503, 0.786281, 0.099216),
        (-0.003882, -0.048116, 1.051998),
    ),
    "deutan": (
        (0.367322, 0.860646, -0.227968),
        (0.280085, 0.672501, 0.047413),
        (-0.011820, 0.042940, 0.968881),
    ),
    "tritan": (
        (1.255528, -0.076749, -0.178779),
        (-0.078411, 0.930809, 0.147602),
        (0.004733, 0.691367, 0.303900),
    ),
}


def _srgb_enc(v):
    v = min(1.0, max(0.0, float(v)))
    return 12.92 * v if v <= 0.0031308 else 1.055 * (v ** (1.0 / 2.4)) - 0.055


def cvd_srgb(rgb, kind):
    """Map one sRGB triple through a Machado dichromacy matrix."""
    M = _MACHADO[kind]
    lin_c = (_lin(rgb[0]), _lin(rgb[1]), _lin(rgb[2]))
    out = [sum(M[i][j] * lin_c[j] for j in range(3)) for i in range(3)]
    return tuple(int(round(_srgb_enc(v) * 255)) for v in out)


def apply_cvd_image(im: Image.Image, kind: str | None) -> Image.Image:
    """Simulate a colour-vision deficiency on an already-composited RGB image."""
    if not kind:
        return im.convert("RGB")
    arr = np.asarray(im.convert("RGB"), dtype=np.float64)
    # Vectorised Machado: linearise, multiply, encode.
    v = arr / 255.0
    lin = np.where(v <= 0.04045, v / 12.92, ((v + 0.055) / 1.055) ** 2.4)
    M = np.array(_MACHADO[kind], dtype=np.float64)
    out = lin @ M.T
    enc = np.where(out <= 0.0031308, 12.92 * out, 1.055 * np.power(np.clip(out, 0, None), 1.0 / 2.4) - 0.055)
    return Image.fromarray(np.clip(enc * 255.0, 0, 255).astype(np.uint8), "RGB")


def badge_color(fmt_color):
    """Deeper, slightly punchier shade of the format colour, with enough
    contrast for white text (target ≥ 2.8:1, which is comfortable at badge size).
    """
    c = saturate(darken(fmt_color, 0.10), 0.18)
    # Push darker until contrast is acceptable. Yellow/orange need more.
    for _ in range(16):
        if contrast_ratio(c, (255, 255, 255)) >= 3.15:
            break
        c = darken(c, 0.08)
        c = saturate(c, 0.05)
    return c


def font(size_px: float, weight: int = 800) -> ImageFont.FreeTypeFont:
    size_px = max(1, int(round(size_px)))
    f = ImageFont.truetype(FONT_PATH, size_px)
    try:
        f.set_variation_by_axes([float(np.clip(weight, 200, 1000))])
    except Exception:
        try:
            f.set_variation_by_name("ExtraBold")
        except Exception:
            pass
    return f


# ---------------------------------------------------------------------------
# Seed raster (supersampled)
# ---------------------------------------------------------------------------

def _smoothstep(edge0, edge1, x):
    t = np.clip((x - edge0) / (edge1 - edge0 + 1e-12), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def seed_shape_params(size):
    """Superellipse exponents, lean, aspect and equator for a given icon size.

    n_top < 2 makes a pointed almond tip (n=1 is a sharp diamond). Small
    sizes use a blunter tip so the point doesn't vanish into one pixel.
    n_bot ≥ 2 keeps a plump rounded bottom. lean nudges the tip slightly
    off-centre, like a real sunflower seed.
    """
    # Widest point sits just below centre so the shape reads as an almond /
    # sunflower seed, not a water drop (which is fattest at the very bottom).
    if size <= 16:
        return dict(n_top=1.48, n_bot=2.12, lean=0.04, aspect=1.68, top_frac=0.58)
    if size <= 24:
        return dict(n_top=1.38, n_bot=2.16, lean=0.05, aspect=1.80, top_frac=0.57)
    if size <= 32:
        return dict(n_top=1.30, n_bot=2.18, lean=0.06, aspect=1.90, top_frac=0.56)
    return dict(n_top=1.22, n_bot=2.20, lean=0.07, aspect=2.00, top_frac=0.55)


def local_half_width(hw, ly, ry, n):
    """Outline half-width of a superellipse at vertical offset ly."""
    av = abs(ly) / max(ry, 1e-6)
    inside = max(0.0, 1.0 - av ** n)
    return hw * (inside ** (1.0 / n))


def _seed_fields(W, H, cx, eq_y, hw, top_h, bot_h, n_top=1.24, n_bot=2.32, lean=0.07):
    """Return fields for a pointed-top, rounded-bottom sunflower seed.

    Top and bottom are superellipses joined at the equator (vertical tangent).
    n_top < 2 gives a narrow pointed tip; n_bot > 2 a plump rounded base.
    The centreline leans slightly toward the tip (asymmetric teardrop).
    sdf is a first-order signed distance (negative inside).
    """
    y, x = np.ogrid[0:H, 0:W]
    x = x.astype(np.float64)
    y = y.astype(np.float64)
    ly = y - eq_y  # +y down, so ly < 0 is the tip
    hw = max(hw, 1e-6)
    # Tip leans a little to the left; the equator and base stay centred.
    taper = np.clip(-ly / max(top_h, 1e-6), 0.0, 1.0)
    shift = -lean * hw * taper
    lx = x - (cx + shift)
    ry = np.where(ly < 0.0, top_h, bot_h)
    n = np.where(ly < 0.0, n_top, n_bot)
    # Broadcast column-shaped ogrid results to the full canvas.
    n = np.broadcast_to(n, (H, W)).copy()
    ry = np.broadcast_to(ry, (H, W)).copy()
    ly = np.broadcast_to(ly, (H, W)).copy()
    lx = np.broadcast_to(lx, (H, W)).copy()
    ry_safe = np.maximum(ry, 1e-6)
    au = np.abs(lx) / hw
    av = np.abs(ly) / ry_safe
    # f = |u|^n + |v|^n - 1
    f = np.power(au + 1e-16, n) + np.power(av + 1e-16, n) - 1.0
    dfx = n * np.power(au + 1e-16, n - 1.0) * np.sign(lx) / hw
    dfy = n * np.power(av + 1e-16, n - 1.0) * np.sign(ly) / ry_safe
    # lx also depends on y through the lean (shift ∝ ly on the top half).
    # d(shift)/dy = lean * hw / top_h  for ly < 0, else 0; d(lx)/dy = -that.
    dshift_dy = np.where(ly < 0.0, lean * hw / max(top_h, 1e-6), 0.0)
    dfy = dfy + dfx * (-dshift_dy)
    grad_len = np.sqrt(dfx * dfx + dfy * dfy + 1e-16)
    sdf = f / grad_len
    u = lx / hw
    v = ly / ry_safe
    r_n = f + 1.0  # |u|^n + |v|^n, 1 on the outline
    return lx, ly, ry_safe, u, v, r_n, sdf, n


def render_seed_layer(W, H, cx, eq_y, hw, top_h, bot_h, fmt_color, n_stripes, aa_px,
                      lighting=1.0, n_top=1.24, n_bot=2.32, lean=0.07):
    """RGBA seed with 3D shading and optional vertical stripes.

    lighting=1 is the full soft-3D look; lower values flatten the shading so
    16–24 px icons stay a solid, readable colour instead of a pastel mush.
    """
    lx, ly, ry, u, v, r_n, sdf, n = _seed_fields(
        W, H, cx, eq_y, hw, top_h, bot_h, n_top=n_top, n_bot=n_bot, lean=lean
    )

    # Surface z and normal of the superellipsoid cap
    # |u|^n + |v|^n + |z/d|^n = 1, with d ≈ hw * 0.95 for a rounded belly.
    depth = hw * 0.95
    inside = r_n < 1.0
    z = np.zeros_like(r_n)
    z[inside] = depth * np.power(np.clip(1.0 - r_n[inside], 0.0, 1.0), 1.0 / n[inside])
    # Gradient of the implicit, pointing outward.
    au = np.abs(lx) / max(hw, 1e-6)
    av = np.abs(ly) / np.maximum(ry, 1e-6)
    az = np.abs(z) / max(depth, 1e-6)
    nx = n * np.power(au + 1e-16, n - 1.0) * np.sign(lx) / max(hw, 1e-6)
    ny = n * np.power(av + 1e-16, n - 1.0) * np.sign(ly) / np.maximum(ry, 1e-6)
    nz = n * np.power(az + 1e-16, n - 1.0) * np.sign(z) / max(depth, 1e-6)
    nlen = np.sqrt(nx * nx + ny * ny + nz * nz + 1e-16)
    nx, ny, nz = nx / nlen, ny / nlen, nz / nlen

    # Soft wrap lighting from upper-left (x left, y up, z toward camera).
    Lx, Ly, Lz = -0.42, -0.62, 0.66
    llen = math.sqrt(Lx * Lx + Ly * Ly + Lz * Lz)
    Lx, Ly, Lz = Lx / llen, Ly / llen, Lz / llen
    ndotl = nx * Lx + ny * Ly + nz * Lz
    wrap = 0.35
    diffuse = np.clip((ndotl + wrap) / (1.0 + wrap), 0.0, 1.0)

    # Colours derived from the format swatch: pastel body, lighter stripes,
    # deeper rim. Matches concept A (light seed, deeper badge).
    body = np.array(lighten(fmt_color, 0.34), dtype=np.float64)
    valley = np.array(lighten(fmt_color, 0.10), dtype=np.float64)
    stripe_c = np.array(lighten(fmt_color, 0.70), dtype=np.float64)
    hi_c = np.array(lighten(saturate(fmt_color, -0.1), 0.84), dtype=np.float64)
    rim_c = np.array(mix_rgb(fmt_color, darken(fmt_color, 0.22), 0.55), dtype=np.float64)
    # At tiny sizes, keep the seed a touch more saturated so it doesn't wash out.
    if lighting < 0.85:
        body = np.array(lighten(fmt_color, 0.22 + 0.12 * lighting), dtype=np.float64)
        valley = body * 0.96
        hi_c = np.array(lighten(fmt_color, 0.55), dtype=np.float64)

    # Base lit colour: valleys a touch deeper on the shaded side.
    # Flatten shading at small sizes (lighting < 1): pull diffuse toward mid-grey.
    if lighting < 0.999:
        mid = 0.72
        diffuse = mid + (diffuse - mid) * lighting
    lit = diffuse[..., None]
    base = valley * (1.0 - lit) + body * lit

    # Vertical stripes that follow the seed contour and taper into the tip.
    if n_stripes > 0:
        local_hw = hw * np.power(
            np.clip(1.0 - np.power(np.abs(v), n), 0.0, 1.0), 1.0 / n
        )
        u_follow = lx / np.maximum(local_hw, 1e-6)
        if n_stripes == 1:
            # Dedicated 16–24 px drawing: one bold centre vein so the seed
            # still reads as a seed, not a plain drop or flame.
            centers = np.array([0.0])
            half = 0.28
            stripe_c = np.array(lighten(fmt_color, 0.82), dtype=np.float64)
        elif n_stripes == 2:
            centers = np.array([-0.28, 0.28])
            half = 0.15
        elif n_stripes == 3:
            centers = np.array([-0.42, 0.0, 0.42])
            half = 0.11
        else:
            centers = np.array([-0.52, -0.17, 0.17, 0.52])
            half = 0.115
        stripe = np.zeros_like(r_n)
        for k in centers:
            stripe = np.maximum(stripe, np.exp(-0.5 * ((u_follow - k) / half) ** 2))
        # Fade at the outline and a little at the rounded base, but let the
        # stripes run well into the pointed tip so they converge there.
        stripe *= _smoothstep(0.96, 0.78, np.abs(u_follow))
        # v is 0 at the equator, -1 at the tip, +1 at the base.
        stripe *= _smoothstep(0.97, 0.82, np.maximum(v, 0.0))          # base only
        stripe *= _smoothstep(0.995, 0.92, np.maximum(-v, 0.0))        # barely fade at tip
        stripe = np.clip(stripe, 0.0, 1.0)
        mix_k = 1.0 if n_stripes == 1 else 0.92
        base = base * (1.0 - stripe[..., None] * mix_k) + stripe_c * (stripe[..., None] * mix_k)
        # Re-apply a little lighting so stripes aren't flat stickers.
        base = base * (0.78 + 0.22 * lit)

    # Soft specular highlight (Apple-like oval, upper-left).
    # Half-vector approx with a view of (0,0,1).
    Hx, Hy, Hz = Lx, Ly, Lz + 1.0
    hlen = math.sqrt(Hx * Hx + Hy * Hy + Hz * Hz)
    spec = np.clip(nx * (Hx / hlen) + ny * (Hy / hlen) + nz * (Hz / hlen), 0.0, 1.0)
    spec = spec ** 18
    # Extra painted soft glow, slightly left of centre and toward the tip.
    rad = np.power(np.maximum(r_n, 0.0), 1.0 / n)
    glow = np.exp(-0.5 * (((u + 0.18) / 0.42) ** 2 + ((v + 0.38) / 0.34) ** 2))
    glow *= _smoothstep(1.0, 0.55, rad)
    highlight = np.clip(0.55 * spec + 0.42 * glow, 0.0, 1.0)
    base = base * (1.0 - highlight[..., None] * 0.70) + hi_c * (highlight[..., None] * 0.70)

    # Rim / ambient occlusion: slightly darker toward the outline and the base.
    rim = _smoothstep(-aa_px * 0.2, aa_px * 3.8, sdf)  # 0 inside, 1 at/outside edge
    # We only want this on the interior side of the edge.
    ao = _smoothstep(-aa_px * 6.0, -aa_px * 0.4, sdf)  # 1 deep inside, 0 at edge
    base = base * (0.78 + 0.22 * ao[..., None]) + rim_c * (1.0 - ao)[..., None] * 0.35
    # A touch darker toward the bottom (gravity / contact).
    belly = _smoothstep(-0.15, 0.85, v)
    base = base * (1.0 - 0.10 * belly[..., None]) + rim_c * (0.10 * belly[..., None])

    # Alpha with supersampled AA along the SDF.
    alpha = 1.0 - _smoothstep(-0.6 * aa_px, 0.6 * aa_px, sdf)
    # Premultiply-safe straight alpha RGBA.
    rgba = np.zeros((H, W, 4), dtype=np.float64)
    rgba[..., 0] = np.clip(base[..., 0], 0, 255)
    rgba[..., 1] = np.clip(base[..., 1], 0, 255)
    rgba[..., 2] = np.clip(base[..., 2], 0, 255)
    rgba[..., 3] = np.clip(alpha * 255.0, 0, 255)

    return rgba


def render_shadow(W, H, cx, eq_y, hw, bot_h, aa_px, strength):
    """Soft contact shadow sitting just under the seed."""
    if strength <= 0.001:
        return np.zeros((H, W, 4), dtype=np.float64)
    y, x = np.ogrid[0:H, 0:W]
    # Ellipse centred a little below the seed's bottom, slightly wider than the seed.
    scx = cx + hw * 0.04
    scy = eq_y + bot_h * 0.82
    sx = hw * 0.86
    sy = bot_h * 0.38
    rx = (x - scx) / max(sx, 1e-6)
    ry = (y - scy) / max(sy, 1e-6)
    d2 = rx * rx + ry * ry
    fall = np.exp(-d2 * 1.15)
    a = fall * strength * 255.0
    rgba = np.zeros((H, W, 4), dtype=np.float64)
    # Neutral warm-gray shadow so it works on both light and dark backgrounds
    # without a coloured halo.
    rgba[..., 0] = 40
    rgba[..., 1] = 32
    rgba[..., 2] = 30
    rgba[..., 3] = np.clip(a, 0, 255 * strength)
    return rgba


def numpy_to_pil(rgba):
    return Image.fromarray(np.clip(rgba, 0, 255).astype(np.uint8), "RGBA")


def composite_np(dst, src):
    """Straight-alpha over, in float 0-255."""
    asrc = src[..., 3:4] / 255.0
    adst = dst[..., 3:4] / 255.0
    out_a = asrc + adst * (1.0 - asrc)
    out = np.zeros_like(dst)
    out[..., 3:4] = out_a * 255.0
    # Avoid /0
    denom = np.maximum(out_a, 1e-8)
    out[..., :3] = (src[..., :3] * asrc + dst[..., :3] * adst * (1.0 - asrc)) / denom
    return out


# ---------------------------------------------------------------------------
# Badge / split chip
# ---------------------------------------------------------------------------

def text_size(draw, text, font_obj):
    l, t, r, b = draw.textbbox((0, 0), text, font=font_obj, anchor="lt")
    return r - l, b - t


def cap_height(font_obj):
    # Use a flat-top capital as the cap metric.
    l, t, r, b = font_obj.getbbox("H", anchor="ls")
    return max(1.0, float(-t))


def badge_metrics(label, size, show_text):
    """Return badge width, height (in final-pixel units) and the font size."""
    if not show_text:
        # Colour dot. Larger at 32 (where we dropped the text) so the format
        # colour still has a clear target. Integers so they snap cleanly.
        if size <= 16:
            d = 5.0
        elif size <= 20:
            d = 6.0
        elif size <= 24:
            d = 7.0
        else:
            d = 8.0
        return d, d, 0

    # Badge height scales with the icon, with a floor so 48 px type stays clear.
    h = max(11.0, size * 0.22)
    # Pad and find a font that fits the cap into ~62% of badge height.
    target_cap = h * 0.62
    # Start from a generous size and shrink.
    fsize = target_cap * 1.35
    f = font(fsize, 800)
    # Nunito cap is a bit below nominal size; iterate once.
    ch = cap_height(f)
    if ch > 0:
        fsize = fsize * (target_cap / ch)
        f = font(fsize, 800)
        ch = cap_height(f)
    tmp = Image.new("L", (8, 8))
    d = ImageDraw.Draw(tmp)
    tw, th = text_size(d, label, f)
    pad_x = max(3.0, h * 0.28)
    w = tw + 2.0 * pad_x
    # Keep the badge from getting awkwardly wide on 3-letter labels at 48 px.
    max_w = size * 0.58
    if w > max_w and size >= 48:
        # Tighten the font slightly.
        scale = max_w / w
        # Don't shrink so far that the cap drops below ~6.5 px.
        min_scale = 6.5 / max(ch, 1e-6)
        scale = max(scale, min(1.0, min_scale))
        fsize *= scale
        f = font(fsize, 800)
        tw, th = text_size(d, label, f)
        w = tw + 2.0 * pad_x
    return w, h, fsize


def should_draw_text(size, label):
    """16 / 20 / 24 / 32: colour dot only. 48+: full badge text.

    At 32 px a 3-letter label caps out around 6–7 px and reads as mush
    (, RAR, ZST especially), so those sizes stay as a dot.
    """
    return size >= 48


def draw_badge(canvas, box, label, fill, show_text, font_size, ss):
    """Draw the rounded badge (or colour dot) onto a PIL RGBA image.

    box is (x0,y0,x1,y1) in canvas pixels. ss is the supersample factor, used
    only for a hint on outline thickness.
    """
    x0, y0, x1, y1 = box
    w, h = x1 - x0, y1 - y0
    if w <= 0 or h <= 0:
        return
    d = ImageDraw.Draw(canvas)

    if not show_text:
        # Solid colour dot (no hairline ring — that was a later dark-bg tweak).
        d.ellipse((x0, y0, x1, y1), fill=fill + (255,))
        return

    radius = h * 0.42
    # Soft shadow under the text badge.
    if h >= 8:
        shadow = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
        sd = ImageDraw.Draw(shadow)
        shift = max(1, int(round(h * 0.06)))
        sd.rounded_rectangle(
            (x0, y0 + shift, x1, y1 + shift),
            radius=radius,
            fill=(40, 30, 30, 50),
        )
        shadow = shadow.filter(ImageFilter.GaussianBlur(radius=max(1, int(ss * 0.6))))
        canvas.alpha_composite(shadow)

    d.rounded_rectangle((x0, y0, x1, y1), radius=radius, fill=fill + (255,))

    if font_size > 0:
        f = font(font_size, 800)
        cx = (x0 + x1) / 2.0
        cy = (y0 + y1) / 2.0
        # Nunito sits a hair high with anchor=mm; nudge down ~2% of height.
        d.text((cx, cy + h * 0.02), label, font=f, fill=(255, 255, 255, 255), anchor="mm")


def split_chip_metrics(size, show_text_on_chip):
    """Lower-right split marker, in final pixels.

    16–24 px: not used (render_icon draws two colour dots at the bottom-left).
    32 px: compact two-bar chip (letters would smudge).
    48+ px: "1/n" in the same typography as the format badge — the cap-height
    at 48 px is enough for 1/n to stay clear, matching ZIP/7Z at that size.
    """
    if size < 48:
        # Keep the chip small enough that the seed stays the main shape.
        if size <= 16:
            return 5.0, 5.0, False, 0
        if size <= 24:
            return 6.0, 5.5, False, 0
        return 8.0, 7.0, False, 0
    # Match format-badge typography so "1/n" is as clear as "ZIP".
    h = max(12.0, size * 0.20)
    target_cap = h * 0.58
    fsize = target_cap * 1.35
    f = font(fsize, 800)
    ch = cap_height(f)
    if ch > 0:
        fsize = fsize * (target_cap / ch)
        f = font(fsize, 800)
    tmp = Image.new("L", (8, 8))
    d = ImageDraw.Draw(tmp)
    tw, _ = text_size(d, "1/n", f)
    w = tw + h * 0.48
    return w, h, True, fsize


def draw_split_chip(canvas, box, fmt_color, with_text, font_size, ss):
    x0, y0, x1, y1 = box
    w, h = x1 - x0, y1 - y0
    if w <= 0 or h <= 0:
        return
    d = ImageDraw.Draw(canvas)
    radius = h * 0.40
    # White chip with a deeper-colour outline and "1/n" in the badge colour.
    deep = badge_color(fmt_color)
    outline = max(1, int(round(ss * (0.7 if with_text else 0.85))))
    # Soft shadow
    if h >= 6:
        shadow = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
        sd = ImageDraw.Draw(shadow)
        shift = max(1, int(round(h * 0.08)))
        sd.rounded_rectangle(
            (x0, y0 + shift, x1, y1 + shift),
            radius=radius,
            fill=(40, 30, 30, 45),
        )
        shadow = shadow.filter(ImageFilter.GaussianBlur(radius=max(1, int(ss * 0.5))))
        canvas.alpha_composite(shadow)
    d.rounded_rectangle((x0, y0, x1, y1), radius=radius, fill=(255, 255, 255, 255))
    d.rounded_rectangle((x0, y0, x1, y1), radius=radius, outline=deep + (255,), width=outline)
    if with_text and font_size > 0:
        f = font(font_size, 800)
        cx = (x0 + x1) / 2.0
        cy = (y0 + y1) / 2.0
        d.text((cx, cy + h * 0.03), "1/n", font=f, fill=deep + (255,), anchor="mm")
    elif not with_text:
        # Two tiny stacked bars — a "split" mark that survives at 16 px.
        bar_w = w * 0.46
        bar_h = h * 0.22
        gap = h * 0.10
        cx = (x0 + x1) / 2.0
        cy = (y0 + y1) / 2.0
        r = bar_h * 0.45
        d.rounded_rectangle(
            (cx - bar_w / 2, cy - gap / 2 - bar_h, cx + bar_w / 2, cy - gap / 2),
            radius=r,
            fill=deep + (255,),
        )
        d.rounded_rectangle(
            (cx - bar_w / 2, cy + gap / 2, cx + bar_w / 2, cy + gap / 2 + bar_h),
            radius=r,
            fill=deep + (255,),
        )


# ---------------------------------------------------------------------------
# Full icon
# ---------------------------------------------------------------------------

def supersample_factor(size):
    if size <= 24:
        return 8
    if size <= 48:
        return 6
    if size <= 128:
        return 4
    return 3


def n_stripes_for(size):
    # Soft vertical stripes at every size (the later 16–24 single-stripe
    # drawing is not used). 32 and below: three; 48+: four.
    if size < 48:
        return 3
    return 4


def tilt_deg_for(size):
    """Clockwise tilt in degrees, tip leaning toward the top-right.

    16 px stays perfectly upright so the single centre stripe stays crisp;
    20–32 px get a hint (3–5°); 48 px and up use a clear ~15° lean.
    """
    if size <= 16:
        return 0.0
    if size <= 24:
        return 3.0
    if size <= 32:
        return 5.0
    return 15.0


def _rot_cw(x, y, cx, cy, deg):
    """Rotate a screen-space point clockwise around (cx, cy)."""
    th = math.radians(deg)
    dx, dy = x - cx, y - cy
    c, s = math.cos(th), math.sin(th)
    return cx + dx * c - dy * s, cy + dx * s + dy * c



# ---------------------------------------------------------------------------
# Hand-pixel 16 / 20 / 24 px seeds (no supersampling, no antialias)
# ---------------------------------------------------------------------------

# Approved fat-teardrop (zip 16 px preview-16b). Solid fill, crisp 1 px
# outline, optional 1 px highlight, 2×2 dot at 16 (3×3 at 24). Split = two dots.
PIXEL_VARIANT = "fat-teardrop"

# Per-row (x0, x1) inclusive outline spans. 16 px matches the approved zip seed.
# 24 px is the same teardrop, hand-scaled (not a nearest-neighbour upsample).
_FAT_SPANS_16 = {
    1: (6, 6),
    2: (5, 7),
    3: (4, 8),
    4: (3, 9),
    5: (2, 9),
    6: (2, 10),
    7: (1, 10),
    8: (1, 10),   # belly ~60–65%
    9: (1, 10),
    10: (2, 10),
    11: (2, 9),
    12: (3, 9),
    13: (3, 8),
    14: (4, 7),   # rounded wide bottom
}
_FAT_SPANS_20 = {
    1: (7, 7),
    2: (6, 8),
    3: (5, 9),
    4: (4, 10),
    5: (3, 10),
    6: (3, 11),
    7: (2, 11),
    8: (2, 12),
    9: (2, 12),
    10: (2, 12),
    11: (3, 12),
    12: (3, 11),
    13: (4, 11),
    14: (4, 10),
    15: (5, 9),
    16: (6, 8),
}
_FAT_SPANS_24 = {
    1: (9, 9),
    2: (8, 10),
    3: (7, 11),
    4: (6, 12),
    5: (5, 13),
    6: (4, 13),
    7: (4, 14),
    8: (3, 14),
    9: (3, 15),
    10: (2, 15),
    11: (2, 16),
    12: (2, 16),  # belly ~57–67%
    13: (2, 16),
    14: (2, 16),
    15: (3, 16),
    16: (3, 15),
    17: (4, 14),
    18: (5, 14),
    19: (5, 13),
    20: (6, 13),
    21: (7, 12),  # rounded wide bottom (~6 px, matches 16 px proportion)
}


def _pixel_layout(size, variant="fat-teardrop"):
    """Return spans, highlight pixel, and format-dot placement."""
    if size <= 16:
        return {
            "spans": _FAT_SPANS_16,
            "highlight": (3, 5),
            "dot": 2,
            "dot_x": 13,
            "dot_y": 1,
        }
    if size <= 20:
        return {
            "spans": _FAT_SPANS_20,
            "highlight": (4, 6),
            "dot": 2,
            "dot_x": 16,
            "dot_y": 1,
        }
    return {
        "spans": _FAT_SPANS_24,
        "highlight": (5, 7),
        "dot": 3,
        "dot_x": 20,
        "dot_y": 1,
    }


def _pixel_colours(fmt_color):
    body = lighten(fmt_color, 0.28)
    outline = darken(saturate(fmt_color, 0.08), 0.52)
    # Keep the outline a touch lighter than pure black so mid/dark seeds
    # (ZST, ISO, GZ) don't dissolve completely into #202020 — the fill
    # still carries the silhouette.
    outline = mix_rgb(outline, fmt_color, 0.12)
    highlight = lighten(body, 0.45)
    return body, outline, highlight


def _put(arr, x, y, rgb):
    if 0 <= x < arr.shape[1] and 0 <= y < arr.shape[0]:
        arr[y, x, 0] = rgb[0]
        arr[y, x, 1] = rgb[1]
        arr[y, x, 2] = rgb[2]
        arr[y, x, 3] = 255


def _fill_square(arr, x, y, d, rgb):
    for yy in range(y, y + d):
        for xx in range(x, x + d):
            _put(arr, xx, yy, rgb)


def render_pixel_icon(key: str, size: int, variant: str = "fat-teardrop") -> Image.Image:
    """1:1 hand-pixel fat-teardrop seed for 16 / 20 / 24 px. No AA.

    Pointed 1 px apex, curved sides, belly at ~60–70% of height, rounded
    wide bottom. Solid fill, crisp 1 px outline, one lighter highlight.
    16 px: 2×2 format dot. 24 px: 3×3. Split formats get two stacked dots.
    """
    _label, fmt_color = FORMATS[key]
    is_split = key.startswith("split-")
    body, outline, hi = _pixel_colours(fmt_color)
    deep = badge_color(fmt_color)
    lay = _pixel_layout(size, variant)
    spans = lay["spans"]
    dot, dot_x, dot_y = lay["dot"], lay["dot_x"], lay["dot_y"]

    arr = np.zeros((size, size, 4), dtype=np.uint8)
    last_y = max(spans)
    for y, (x0, x1) in spans.items():
        if y >= size:
            break
        for x in range(x0, x1 + 1):
            is_edge = (y == last_y) or x == x0 or x == x1 or x0 == x1
            _put(arr, x, y, outline if is_edge else body)
    hx, hy = lay["highlight"]
    if 0 <= hy < size and 0 <= hx < size and arr[hy, hx, 3]:
        _put(arr, hx, hy, hi)

    def dots_clear(x, y, n_dots):
        h = n_dots * dot + (n_dots - 1)
        if x < 0 or y < 0 or x + dot > size or y + h > size:
            return False
        for k in range(n_dots):
            yy = y + k * (dot + 1)
            for dy in range(dot):
                for dx in range(dot):
                    if arr[yy + dy, x + dx, 3] != 0:
                        return False
        return True

    n_dots = 2 if is_split else 1
    dx, dy = dot_x, dot_y
    if not dots_clear(dx, dy, n_dots):
        placed = False
        for nx in range(dx, size - dot + 1):
            if dots_clear(nx, dy, n_dots):
                dx, placed = nx, True
                break
        if not placed:
            for ny in range(dy, size - (n_dots * dot + n_dots - 1) + 1):
                if dots_clear(dx, ny, n_dots):
                    dy, placed = ny, True
                    break
        if not placed:
            dx, dy = size - dot, 0
            if is_split and dy + 2 * dot + 1 > size:
                dx, dy = size - 2 * dot - 1, 0
                _fill_square(arr, dx, dy, dot, deep)
                _fill_square(arr, dx + dot + 1, dy, dot, deep)
                return Image.fromarray(arr, "RGBA")
    _fill_square(arr, dx, dy, dot, deep)
    if is_split:
        _fill_square(arr, dx, dy + dot + 1, dot, deep)
    return Image.fromarray(arr, "RGBA")


def _shift_np(arr, dx, dy):
    """Move an RGBA array by whole pixels, filling with transparent."""
    h, w = arr.shape[:2]
    out = np.zeros_like(arr)
    xs0, xs1 = max(0, -dx), min(w, w - dx)
    ys0, ys1 = max(0, -dy), min(h, h - dy)
    if xs1 > xs0 and ys1 > ys0:
        out[ys0 + dy:ys1 + dy, xs0 + dx:xs1 + dx] = arr[ys0:ys1, xs0:xs1]
    return out


def render_icon(key: str, size: int, tilt: float | None = None, badge: bool = True, shadow: bool = True) -> Image.Image:
    """One icon. The seed body is centred on the canvas on its own (bbox after tilt:
    equal left/right, equal top/bottom margin); the badge and split chip are laid on top afterwards.
    badge=False / shadow=False draw the seed body alone (same placement), for measuring."""
    label, fmt_color = FORMATS[key]
    is_split = key.startswith("split-")
    show_text = should_draw_text(size, label)
    ss = supersample_factor(size)
    W = size * ss

    shape = seed_shape_params(size)
    if size <= 16:
        pad, lighting = max(1.0, size * 0.045), 0.45
    elif size <= 24:
        pad, lighting = max(1.05, size * 0.05), 0.65
    elif size <= 32:
        pad, lighting = max(1.1, size * 0.05), 0.85
    else:
        pad, lighting = max(1.2, size * 0.055), 1.0
    if tilt is None:
        tilt = tilt_deg_for(size)
    aspect, top_frac = shape["aspect"], shape["top_frac"]
    n_top, n_bot, lean = shape["n_top"], shape["n_bot"], shape["lean"]
    m = min_margin_for(size)
    avail = size - 2 * m
    seed_h = size - pad * 2.05
    if tilt >= 10:
        seed_h *= 0.92
    shadow_k = 0.0 if (size <= 20 or not shadow) else (0.12 if size <= 32 else 0.22)
    cx = size / 2.0
    mid_y = size / 2.0
    aa = float(ss)

    def build(sh):
        seed_w = sh / aspect
        top_h = sh * top_frac
        bot_h = sh - top_h
        seed_top = (size - sh) / 2.0
        eq_y = seed_top + top_h
        args = (W, W, cx * ss, eq_y * ss, (seed_w / 2.0) * ss)
        seed = render_seed_layer(
            *args, top_h * ss, bot_h * ss, fmt_color, n_stripes_for(size), aa,
            lighting=lighting, n_top=n_top, n_bot=n_bot, lean=lean,
        )
        shd = render_shadow(*args, bot_h * ss, aa, shadow_k)
        seed_i, shd_i = numpy_to_pil(seed), numpy_to_pil(shd)
        if abs(tilt) >= 0.5:
            rot = dict(resample=Image.Resampling.BICUBIC, center=(cx * ss, mid_y * ss), fillcolor=(0, 0, 0, 0))
            seed_i = seed_i.rotate(-tilt, **rot)
            shd_i = shd_i.rotate(-tilt, **rot)
        box = content_bbox(seed_i, 4 * 1)
        return seed_i, shd_i, box, seed_w, seed_top

    for _ in range(4):
        seed_i, shd_i, box, seed_w, seed_top = build(seed_h)
        bw_f = (box[2] - box[0]) / ss
        bh_f = (box[3] - box[1]) / ss
        if max(bw_f, bh_f) <= avail + 0.01:
            break
        seed_h *= avail / max(bw_f, bh_f) * 0.995

    # Put the seed's own bbox in the middle: whole final pixels, equal margins (leftover odd pixel goes right/bottom)
    left_px = int((size - bw_f) / 2.0)
    top_px = int((size - bh_f) / 2.0)
    dx = left_px * ss - box[0]
    dy = top_px * ss - box[1]
    seed_a = _shift_np(np.asarray(seed_i).astype(np.float64), dx, dy)
    shd_a = _shift_np(np.asarray(shd_i).astype(np.float64), dx, dy)
    # The soft edge of the tip can read a pixel beyond the supersampled box: measure the final-size seed and nudge by whole pixels
    for _ in range(2):
        fb = content_bbox(numpy_to_pil(seed_a).resize((size, size), Image.Resampling.LANCZOS), 4)
        nx = ((size - fb[2]) - fb[0]) // 2
        ny = ((size - fb[3]) - fb[1]) // 2
        if nx == 0 and ny == 0:
            break
        seed_a = _shift_np(seed_a, nx * ss, ny * ss)
        shd_a = _shift_np(shd_a, nx * ss, ny * ss)
        dx += nx * ss
        dy += ny * ss
    # Fade the contact shadow out before the canvas edge so it is never cut off
    yy, xx = np.mgrid[0:W, 0:W]
    edge = np.minimum(np.minimum(xx, W - 1 - xx), np.minimum(yy, W - 1 - yy)) / float(ss)
    t = np.clip(edge / max(2.0, size * 0.04), 0.0, 1.0)
    shd_a[..., 3] *= t * t * (3.0 - 2.0 * t)
    acc = composite_np(shd_a, seed_a)
    canvas = numpy_to_pil(acc)
    ox, oy = dx / ss, dy / ss  # placement offset in final pixels

    def at(px, py):
        x, y = _rot_cw(px, py, cx, mid_y, tilt)
        return x + ox, y + oy

    if badge:
        bw, bh, bfont = badge_metrics(label, size, show_text)
        tip_x, tip_y = at(cx, seed_top)
        sh_x, _ = at(cx + seed_w * 0.22, seed_top + seed_h * 0.18)
        limit = size - 1.0 if size < 48 else size - 1.0 - max(1.0, size / 128.0)  # the badge's own soft shadow spills ~1 px past its box
        top_min = float(m) if size < 48 else max(1.0, size / 64.0)
        k = 1.0
        for _ in range(8):
            w_k, h_k = bw * k, bh * k
            overlap = w_k * (0.28 if show_text else 0.30)
            b_left = sh_x - overlap
            b_top = max(top_min, tip_y + size * 0.015)
            if b_left + w_k > limit:
                # slide left over the seed first (at most a quarter of the badge), then shrink
                slide = min(b_left + w_k - limit, w_k * 0.25)
                b_left -= slide
            if b_left + w_k <= limit + 0.01 or not show_text or k <= 0.8:
                break
            k -= 0.05
        w_k, h_k = bw * k, bh * k
        b_right = b_left + w_k
        if b_right > limit:
            b_left -= b_right - limit
        b_bottom = b_top + h_k
        if not show_text:
            b_left, b_top = float(round(b_left)), float(round(b_top))
            b_right, b_bottom = b_left + round(bw), b_top + round(bh)
            if b_right > limit:
                b_left -= b_right - limit
                b_right = limit
            if b_top < top_min:
                b_bottom += top_min - b_top
                b_top = top_min
            b_left = max(b_left, float(m))
        else:
            b_right = b_left + w_k
        draw_badge(canvas, (b_left * ss, b_top * ss, b_right * ss, b_bottom * ss), label, badge_color(fmt_color), show_text, bfont * k * ss, ss)
        if is_split and size <= 24:
            # 16 / 24 px: two small colour dots at the bottom-left (same solid-circle style as the
            # format colour dot, but smaller so the pair does not overpower the seed).
            # A "1/n" chip is unreadable here.
            dw = 3.0 if size <= 16 else 4.0
            gap, margin = 1.0, 2.0  # 2 px so the soft edge after downsampling still leaves ~1 px
            d_left = float(round(margin))
            y1 = float(size - margin) - dw
            y0 = y1 - gap - dw
            deep = badge_color(fmt_color)
            for top in (y0, y1):
                draw_badge(canvas, (d_left * ss, top * ss, (d_left + dw) * ss, (top + dw) * ss), label, deep, False, 0, ss)
        elif is_split:
            sw, sh_, s_text, s_font = split_chip_metrics(size, True)
            br_x, br_y = at(cx + seed_w * 0.35, seed_top + seed_h * 0.92)
            c_right = min(limit, max(br_x + sw * 0.25, sw + pad))
            c_bottom = min(limit, max(br_y + sh_ * 0.15, sh_ + pad))
            c_left, c_top = c_right - sw, c_bottom - sh_
            if not s_text:
                c_left, c_top = float(round(c_left)), float(round(c_top))
                c_right, c_bottom = c_left + round(sw), c_top + round(sh_)
            draw_split_chip(canvas, (c_left * ss, c_top * ss, c_right * ss, c_bottom * ss), fmt_color, s_text, s_font * ss, ss)

    out = canvas.resize((size, size), Image.Resampling.LANCZOS)
    arr = np.asarray(out).copy()
    arr[arr[..., 3] < 8] = 0  # drop the faint blur tail so the canvas edge stays clear
    return Image.fromarray(arr, "RGBA")


def seed_margins(key: str, size: int):
    """(left, right, top, bottom) transparent margin in final pixels of the seed body alone."""
    box = content_bbox(render_icon(key, size, badge=False, shadow=False), 4)
    return box[0], size - box[2], box[1], size - box[3]


# ---------------------------------------------------------------------------
# Centre the finished drawing
# ---------------------------------------------------------------------------

def min_margin_for(size: int) -> int:
    """About 1 px at 16, more in proportion at larger sizes (size/16)."""
    return max(1, int(round(size / 16.0)))


def content_bbox(im: Image.Image, thr: int = 4):
    """Inclusive-end box (x0, y0, x1, y1) of pixels with alpha >= thr, or None."""
    a = np.asarray(im)
    m = a[..., 3] >= thr
    if not m.any():
        return None
    ys, xs = np.where(m)
    return int(xs.min()), int(ys.min()), int(xs.max()) + 1, int(ys.max()) + 1


def center_drawing(im: Image.Image, size: int, thr: int = 4) -> Image.Image:
    """Translate (and shrink if needed) so the whole drawing has equal left/right
    and equal top/bottom margins, and nothing touches the canvas edge.

    The box is the seed plus the badge (and the split chip if present).
    After any resize the box is cropped again, so a soft fringe cannot lean the drawing.
    A 1 px difference is allowed when the leftover width or height is odd.
    """
    def tight(img):
        a = np.asarray(img).copy()
        a[a[..., 3] < thr] = 0
        img = Image.fromarray(a, "RGBA")
        box = content_bbox(img, thr)
        if box is None:
            return img
        return img.crop(box)

    cropped = tight(im)
    cw, ch = cropped.size
    if cw == 0 or ch == 0:
        return Image.new("RGBA", (size, size), (0, 0, 0, 0))
    m = min_margin_for(size)
    max_side = size - 2 * m
    if cw > max_side or ch > max_side:
        scale = min(max_side / cw, max_side / ch)
        nw = max(1, min(max_side, int(round(cw * scale))))
        nh = max(1, min(max_side, int(round(ch * scale))))
        cropped = tight(cropped.resize((nw, nh), Image.Resampling.LANCZOS))
        if cropped.size[0] > max_side or cropped.size[1] > max_side:
            nw = min(cropped.size[0], max_side)
            nh = min(cropped.size[1], max_side)
            cropped = tight(cropped.resize((nw, nh), Image.Resampling.LANCZOS))
    cw, ch = cropped.size
    out = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    # Copy RGBA as-is. Passing the image as a mask would multiply alpha by itself and shrink soft edges unevenly.
    out.paste(cropped, ((size - cw) // 2, (size - ch) // 2))
    a = np.asarray(out).copy()
    a[a[..., 3] < thr] = 0
    return Image.fromarray(a, "RGBA")


# ---------------------------------------------------------------------------
# ICO writer (PNG-compressed frames, Vista+), same layout as gen_icons.py
# ---------------------------------------------------------------------------

def save_ico(images: dict[int, Image.Image], dest: Path) -> None:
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


# ---------------------------------------------------------------------------
# Searching hamster
# ---------------------------------------------------------------------------

def extract_hamster(src_path: Path) -> Image.Image:
    """Remove the white background, keep soft edges, crop tight with a margin."""
    im = Image.open(src_path).convert("RGB")
    arr = np.asarray(im).astype(np.int16)
    R, G, B = arr[..., 0], arr[..., 1], arr[..., 2]
    warmth = R - B
    chroma = np.maximum(np.maximum(R, G), B) - np.minimum(np.minimum(R, G), B)
    dist_white = np.maximum(np.maximum(255 - R, 255 - G), 255 - B)

    # Sure foreground: cream body (warm), pink question mark (chroma), dark eyes.
    sure_fg = (warmth >= 6) | (chroma >= 12) | (np.minimum(np.minimum(R, G), B) < 235)
    # Sure background: near-neutral near-white.
    sure_bg = (dist_white <= 5) & (warmth <= 3) & (chroma <= 5) & (~sure_fg)

    # Flood-fill background from the border through sure_bg (and a slightly
    # looser ring so JPEG ringing around the edge gets picked up).
    H, W = R.shape
    loose_bg = (dist_white <= 10) & (warmth <= 5) & (chroma <= 8) & (~sure_fg)
    visited = np.zeros((H, W), dtype=bool)
    from collections import deque

    q = deque()
    # All border pixels that look like background.
    border_idx = []
    for x in range(W):
        border_idx.append((0, x))
        border_idx.append((H - 1, x))
    for y in range(H):
        border_idx.append((y, 0))
        border_idx.append((y, W - 1))
    for y, x in border_idx:
        if loose_bg[y, x] or sure_bg[y, x]:
            visited[y, x] = True
            q.append((y, x))
    while q:
        y, x = q.popleft()
        for dy, dx in ((-1, 0), (1, 0), (0, -1), (0, 1)):
            ny, nx_ = y + dy, x + dx
            if ny < 0 or ny >= H or nx_ < 0 or nx_ >= W:
                continue
            if visited[ny, nx_]:
                continue
            if sure_fg[ny, nx_]:
                continue
            if loose_bg[ny, nx_] or sure_bg[ny, nx_]:
                visited[ny, nx_] = True
                q.append((ny, nx_))

    bg = visited

    # Soft alpha: 0 on flooded background, 1 on sure foreground, ramped in
    # between based on how "white-and-neutral" the pixel is.
    # Start fully opaque, then punch out the flooded bg with a soft fringe.
    alpha = np.ones((H, W), dtype=np.float64)

    # Background-ness of a pixel (0 = solid cream/pink, 1 = pure white).
    # Weight warmth and distance-from-white; cream highlights stay (warmth~12-18
    # even when R is 255).
    bgness = np.clip(dist_white / 14.0, 0.0, 1.0)
    # Warm / chromatic pixels are not background.
    keep = np.clip(np.maximum(warmth / 6.0, chroma / 10.0), 0.0, 1.0)
    fringe = np.clip(bgness * (1.0 - keep), 0.0, 1.0)

    alpha[bg] = 1.0 - _smoothstep(0.15, 0.85, fringe[bg])
    alpha[sure_fg] = np.maximum(alpha[sure_fg], 0.99)
    alpha[sure_bg & bg] = 0.0

    # Feather the cut edge by ~1 px so the cream silhouette isn't crunchy,
    # without eating into the body.
    alpha_img = Image.fromarray((np.clip(alpha, 0, 1) * 255).astype(np.uint8), "L")
    blurred = alpha_img.filter(ImageFilter.GaussianBlur(radius=0.8))
    ba = np.asarray(blurred).astype(np.float64) / 255.0
    # Only use the blur in a narrow band around the edge; keep sure_fg solid
    # and sure_bg fully gone.
    band = (~sure_fg) & (~(sure_bg & bg))
    alpha = np.where(band, ba, alpha)
    alpha[sure_fg] = np.maximum(alpha[sure_fg], 0.99)
    alpha[sure_bg & bg] = np.minimum(alpha[sure_bg & bg], 0.02)
    alpha = np.clip(alpha, 0.0, 1.0)

    # Drop dust so a 1-alpha JPEG speck can't stretch the crop to the frame edge
    # (that was clipping the hamster's belly on the first pass).
    alpha[alpha < 8.0 / 255.0] = 0.0
    alpha = np.clip(alpha, 0.0, 1.0)

    rgba = np.zeros((H, W, 4), dtype=np.uint8)
    rgba[..., :3] = np.asarray(im)
    rgba[..., 3] = (alpha * 255.0 + 0.5).astype(np.uint8)
    rgba[rgba[..., 3] == 0] = 0
    out = Image.fromarray(rgba, "RGBA")

    # Tight crop on meaningfully opaque pixels, then pad to a square with an
    # even margin on every side — the margin is added on a new canvas so a
    # subject that already touched the source edge still gets breathing room.
    mask = rgba[..., 3] >= 16
    if not mask.any():
        return out
    ys, xs = np.where(mask)
    x0, x1 = int(xs.min()), int(xs.max()) + 1
    y0, y1 = int(ys.min()), int(ys.max()) + 1
    cropped = out.crop((x0, y0, x1, y1))
    cw, ch = cropped.size
    margin = int(round(max(cw, ch) * 0.07))
    side = max(cw, ch) + 2 * margin
    square = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    square.paste(
        cropped, ((side - cw) // 2, (side - ch) // 2)
    )
    return square


def export_hamster():
    src = HAMSTER_SRC
    if not src.exists():
        raise SystemExit(f"missing hamster source: {src}")
    master = extract_hamster(src)
    # Work from a larger master so the 256/128/64 exports stay sharp.
    # The cropped square is already ~800+ px; downsample with LANCZOS.
    for s in (256, 128, 64):
        im = master.resize((s, s), Image.Resampling.LANCZOS)
        im = center_drawing(im, s, thr=16)
        dest = HERE / f"hamster_search_{s}.png"
        im.save(dest, "PNG")
        print(f"  wrote {dest.name}  {s}x{s}")
    # Also keep a master for inspection.
    master_dest = HERE / "hamster_search_master.png"
    if max(master.size) > 1024:
        preview = master.resize((1024, 1024), Image.Resampling.LANCZOS)
        preview.save(master_dest, "PNG")
    else:
        master.save(master_dest, "PNG")
    return master


# ---------------------------------------------------------------------------
# Preview sheet
# ---------------------------------------------------------------------------

def make_preview(frames_by_key: dict[str, dict[int, Image.Image]]) -> Image.Image:
    """Every format at 16, 24, 32, 48, 128 on white and on #202020."""
    sizes = (16, 24, 32, 48, 128)
    keys = list(FORMATS.keys())
    label_w = 150
    col_gap = 20
    row_pad = 16
    # Column x offsets: after the label, pack the size ramps left-to-right
    # with the 128 px icon last.
    col_xs = []
    x = label_w
    for s in sizes:
        col_xs.append(x)
        x += s + col_gap
    content_w = x + 20
    row_h = 128 + row_pad
    header_h = 48
    section_gap = 28
    # Two sections (white, dark) + hamster tiles (white row + dark row of 256).
    hamster_h = 52 + 256 + 48 + 256 + 56
    height = (
        header_h
        + 28
        + len(keys) * row_h
        + section_gap
        + header_h
        + 28
        + len(keys) * row_h
        + section_gap
        + hamster_h
        + 30
    )
    width = content_w + 40

    sheet = Image.new("RGB", (width, height), (255, 255, 255))
    draw = ImageDraw.Draw(sheet)
    caption_font = font(18, 700)
    header_font = font(26, 800)
    small_font = font(14, 600)

    def paint_section(top, bg, title, fg):
        # Section background
        body_h = 28 + len(keys) * row_h
        draw.rectangle((0, top, width, top + header_h + body_h), fill=bg)
        draw.text((24, top + 10), title, font=header_font, fill=fg)
        # Column captions
        for s, cx in zip(sizes, col_xs):
            draw.text((cx + 8, top + header_h + 4), f"{s}px", font=small_font, fill=fg)
        y = top + header_h + 28
        for key in keys:
            draw.text((16, y + 128 - 22), key, font=caption_font, fill=fg)
            fr = frames_by_key[key]
            for s, cx in zip(sizes, col_xs):
                # Align all sizes to the bottom of the 128 row so they sit on
                # one baseline, which makes small-size quality easier to judge.
                icon = fr[s]
                px = 20 + cx
                py = y + (128 - s)
                if icon.mode == "RGBA":
                    tmp = Image.new("RGBA", (s, s), bg + ((255,) if len(bg) == 3 else ()))
                    # bg is RGB
                    tmp = Image.new("RGB", (s, s), bg)
                    tmp = tmp.convert("RGBA")
                    tmp.alpha_composite(icon)
                    sheet.paste(tmp.convert("RGB"), (px, py))
                else:
                    sheet.paste(icon, (px, py))
            y += row_h
        return top + header_h + body_h

    y = 0
    y = paint_section(y, (255, 255, 255), "Concept A — white background", (30, 30, 30))
    y += section_gap
    y = paint_section(y, (32, 32, 32), "Concept A — dark background  #202020", (235, 235, 235))
    y += section_gap

    # Hamster searching images.
    draw.rectangle((0, y, width, height), fill=(255, 255, 255))
    draw.text((24, y + 8), "Searching hamster  (white / dark)", font=header_font, fill=(30, 30, 30))
    hx = 24
    hy = y + 52
    for s, name in ((256, "hamster_search_256.png"), (128, "hamster_search_128.png"), (64, "hamster_search_64.png")):
        p = HERE / name
        if not p.exists():
            continue
        im = Image.open(p).convert("RGBA")
        # White tile
        tile = Image.new("RGB", (s + 16, s + 40), (255, 255, 255))
        t = Image.new("RGBA", (s + 16, s + 16), (255, 255, 255, 255))
        t.alpha_composite(im, (8, 8))
        tile.paste(t.convert("RGB"), (0, 0))
        ImageDraw.Draw(tile).text((8, s + 20), f"{s}  white", font=small_font, fill=(30, 30, 30))
        sheet.paste(tile, (hx, hy))
        # Dark tile
        tile2 = Image.new("RGB", (s + 16, s + 40), (32, 32, 32))
        t2 = Image.new("RGBA", (s + 16, s + 16), (32, 32, 32, 255))
        t2.alpha_composite(im, (8, 8))
        tile2.paste(t2.convert("RGB"), (0, 0))
        ImageDraw.Draw(tile2).text((8, s + 20), f"{s}  dark", font=small_font, fill=(230, 230, 230))
        sheet.paste(tile2, (hx, hy + s + 52))
        hx += s + 36

    return sheet


# ---------------------------------------------------------------------------
# Main
# ---------------------------------------------------------------------------


def make_preview_compact() -> Image.Image:
    """1200px-wide white sheet: two rows of 128px icons, then small-size
    samples for zip / 7z / rar / split-zip, with the searching hamster at right.
    Reads the files just written so the sheet matches the deliverables.
    """
    keys = list(FORMATS.keys())
    W = 1200
    margin = 28
    icon = 128
    gap_y = 20
    label_h = 20
    header_h = 22
    # Third row is as tall as the hamster. Fourth block is a dark band
    # with 16/24/32/48 px of every format (3 rows of 5).
    row3_h = 128
    dark_header = 28
    dark_row_h = 48 + 22  # 48 px icons + label
    dark_rows = 3
    dark_pad = 16
    dark_block = dark_pad + dark_header + dark_rows * dark_row_h + 12
    # Tilt comparison: 128 px (zip/7z) + three zoomed small-size rows.
    tilt_128 = 128 + 22
    tilt_zoom = 96 + 22
    tilt_block = header_h + tilt_128 + 12 + 3 * (tilt_zoom + 8) + 8
    H = (
        margin
        + header_h
        + icon
        + label_h
        + gap_y
        + icon
        + label_h
        + gap_y
        + 8
        + header_h
        + row3_h
        + label_h
        + gap_y
        + dark_block
        + gap_y
        + tilt_block
        + margin
    )
    sheet = Image.new("RGB", (W, H), (255, 255, 255))
    d = ImageDraw.Draw(sheet)
    caption = font(15, 650)
    header = font(18, 800)
    fg = (40, 40, 40)

    def paste_rgba(im, x, y):
        if im.mode != "RGBA":
            im = im.convert("RGBA")
        tmp = Image.new("RGBA", im.size, (255, 255, 255, 255))
        tmp.alpha_composite(im)
        sheet.paste(tmp.convert("RGB"), (x, y))

    # Shared grid for both 128 px rows (8 columns): the 7-icon second row
    # left-aligns with the first, leaving the last cell empty.
    inner = W - 2 * margin
    n_cols = 8
    gap_128 = (inner - n_cols * icon) / (n_cols - 1)

    def row_of(keys_slice, top):
        y = top
        for i, key in enumerate(keys_slice):
            x = int(round(margin + i * (icon + gap_128)))
            im = Image.open(HERE / f"fmt-{key}-128.png")
            paste_rgba(im, x, y)
            tw = d.textlength(key, font=caption)
            d.text((x + (icon - tw) / 2, y + icon + 2), key, font=caption, fill=fg)
        return top + icon + label_h

    y = margin
    d.text((margin, y), "128 px  —  all formats", font=header, fill=fg)
    y += header_h
    y = row_of(keys[:8], y)
    y += gap_y
    y = row_of(keys[8:], y)
    y += gap_y + 8

    d.text((margin, y), "16 / 24 / 32 / 48 px   +   searching", font=header, fill=fg)
    y += header_h
    # Small-size groups, bottom-aligned with the 128 hamster on the right.
    samples = ("zip", "7z", "rar", "split-zip")
    sizes = (16, 24, 32, 48)
    hamster = Image.open(HERE / "hamster_search_128.png")
    ham_x = W - margin - 128
    paste_rgba(hamster, ham_x, y)
    tw = d.textlength("searching", font=caption)
    d.text((ham_x + (128 - tw) / 2, y + 128 + 2), "searching", font=caption, fill=fg)

    # Remaining width for the 4 format groups: left-align with a comfortable
    # gap so the row doesn't float in a large empty middle.
    avail_left = margin
    avail_right = ham_x - 28
    avail = avail_right - avail_left
    sg = 8  # gap between sizes in a group
    group_w = 16 + sg + 24 + sg + 32 + sg + 48  # 144
    gg = 36
    block = 4 * group_w + 3 * gg
    if block > avail:
        gg = max(12, (avail - 4 * group_w) / 3)
    gx = avail_left

    for i, key in enumerate(samples):
        ico = Image.open(HERE / f"fmt-{key}.ico")
        # Pillow ICO: seek by size
        frames = {}
        # The ICO may report sizes in info; open each by resizing from the
        # matching frame. Pillow selects the best size with .size / .seek.
        from PIL import IcoImagePlugin  # noqa: F401
        for s in sizes:
            # Re-open and pick the exact frame.
            pass
        x = int(round(gx + i * (group_w + gg)))
        # Bottom-align the size ramp against the hamster.
        cursor = x
        for s in sizes:
            # Extract the exact s×s frame from the ICO.
            frame = _ico_frame(HERE / f"fmt-{key}.ico", s)
            py = y + (128 - s)
            paste_rgba(frame, cursor, py)
            cursor += s + sg
        tw = d.textlength(key, font=caption)
        d.text((x + (group_w - tw) / 2, y + 128 + 2), key, font=caption, fill=fg)

    # Dark-background size ramp for every format, 3 rows of 5.
    y = y + 128 + label_h + gap_y
    dark = (32, 32, 32)
    dark_top = y
    dark_bottom = y + dark_block
    d.rectangle((0, dark_top, W, dark_bottom), fill=dark)
    y += dark_pad
    d.text((margin, y), "16 / 24 / 32 / 48 px  —  dark background  #202020", font=header, fill=(230, 230, 230))
    y += dark_header
    sizes = (16, 24, 32, 48)
    sg = 6
    group_w = 16 + sg + 24 + sg + 32 + sg + 48
    n_dark_cols = 5
    inner = W - 2 * margin
    gap_d = (inner - n_dark_cols * group_w) / (n_dark_cols - 1)

    def paste_on(bg_rgb, im, x, py):
        if im.mode != "RGBA":
            im = im.convert("RGBA")
        tmp = Image.new("RGBA", im.size, bg_rgb + (255,))
        tmp.alpha_composite(im)
        sheet.paste(tmp.convert("RGB"), (x, py))

    for r in range(dark_rows):
        row_keys = keys[r * n_dark_cols : (r + 1) * n_dark_cols]
        for i, key in enumerate(row_keys):
            x = int(round(margin + i * (group_w + gap_d)))
            cursor = x
            for s in sizes:
                frame = _ico_frame(HERE / f"fmt-{key}.ico", s)
                py = y + (48 - s)
                paste_on(dark, frame, cursor, py)
                cursor += s + sg
            tw = d.textlength(key, font=caption)
            d.text((x + (group_w - tw) / 2, y + 48 + 2), key, font=caption, fill=(220, 220, 220))
        y += dark_row_h

    # --- Tilt comparison (0° current vs new) ---
    y = dark_bottom + gap_y
    d.rectangle((0, y, W, H), fill=(255, 255, 255))
    d.text(
        (margin, y),
        "Tilt  —  left: current (0°)    right: new    (16 px stays 0°,  32 px is 5°,  48 px and up are 15°)",
        font=header, fill=fg,
    )
    y += header_h

    def pair_of(key, size, px, py, display=None):
        display = display or size
        for i, tilt in enumerate((0.0, tilt_deg_for(size))):
            icon = render_icon(key, size, tilt=tilt)
            tile = Image.new("RGBA", (size, size), (255, 255, 255, 255))
            tile.alpha_composite(icon.convert("RGBA"))
            if display != size:
                tile = tile.resize((display, display), Image.Resampling.NEAREST)
            sheet.paste(tile.convert("RGB"), (px + i * (display + 6), py + (display - tile.size[1])))
        return 2 * display + 6

    # 128 px: zip and 7z, actual size
    x = margin
    for key in ("zip", "7z"):
        used = pair_of(key, 128, x, y)
        tw = d.textlength(f"{key}  0° | 15°", font=caption)
        d.text((x + (used - tw) / 2, y + 128 + 2), f"{key}  0° | 15°", font=caption, fill=fg)
        x += used + 28
    y += tilt_128 + 12

    # 48 / 32 / 16, zoomed so the difference is visible on this sheet
    for s, zoom, label in ((48, 2, "48 px  (2×)"), (32, 3, "32 px  (3×, 5°)"), (16, 6, "16 px  (6×, stays 0°)")):
        disp = s * zoom
        d.text((margin, y), label, font=caption, fill=fg)
        x = margin + 160
        py = y
        for key in ("zip", "7z", "rar", "split-zip"):
            used = pair_of(key, s, x, py, display=disp)
            tw = d.textlength(key, font=caption)
            d.text((x + (used - tw) / 2, py + disp + 1), key, font=caption, fill=fg)
            x += used + 20
        y += disp + 22

    return sheet


def _ico_frame(path: Path, size: int) -> Image.Image:
    """Load one size from a PNG-compressed multi-size ICO."""
    im = Image.open(path)
    # Pillow exposes available sizes in info['sizes'].
    sizes = sorted(im.info.get("sizes") or {(im.size[0], im.size[1])})
    target = (size, size)
    # IcoImageFile can be asked for a specific size via size= on some versions;
    # fall back to loading all and picking, or re-reading with a resize.
    try:
        # Pillow 10+: Image.open(...); im.size is the largest. To get a
        # specific size, use IcoImagePlugin or reopen and seek.
        from PIL.IcoImagePlugin import IcoImageFile
        ico = IcoImageFile(str(path))
        ico.size = target
        frame = ico.copy().convert("RGBA")
        if frame.size == target:
            return frame
    except Exception:
        pass
    # Manual parse: we wrote PNG frames in SIZES order.
    import struct, io
    data = path.read_bytes()
    _res, _typ, n = struct.unpack_from("<HHH", data, 0)
    for i in range(n):
        w, h, _c, _r, _p, _b, sz, off = struct.unpack_from("<BBBBHHII", data, 6 + 16 * i)
        w = 256 if w == 0 else w
        h = 256 if h == 0 else h
        if w == size and h == size:
            return Image.open(io.BytesIO(data[off:off + sz])).convert("RGBA")
    # Last resort: scale the largest frame (should not run).
    return im.convert("RGBA").resize((size, size), Image.Resampling.LANCZOS)



def make_preview_cvd() -> Image.Image:
    """16 px and 48 px of each unique format under normal vision and three
    Machado 2009 dichromacy simulations, on white and on #202020.

    Split formats share a colour with their base, so they are omitted here
    to keep neighbours easy to compare.
    """
    keys = [k for k in FORMATS if not k.startswith("split-")]
    modes = (
        (None, "Normal"),
        ("protan", "Protanopia"),
        ("deutan", "Deuteranopia"),
        ("tritan", "Tritanopia"),
    )
    margin = 24
    label_w = 90
    cell = 56
    gap = 8
    n = len(keys)
    row_w = n * cell + (n - 1) * gap
    W = max(1200, margin + label_w + row_w + margin)
    # Per mode: header + white (16 row + 48 row + labels) + dark (same) + pad
    white_block = 10 + 20 + 8 + 48 + 16
    dark_block = 10 + 20 + 8 + 48 + 16
    mode_h = 32 + white_block + 8 + dark_block + 16
    table_h = 36 + 18 * 11 + 24 + 20 + 18 * 16 + 24
    title_h = 70
    H = title_h + len(modes) * mode_h + table_h + margin
    sheet = Image.new("RGB", (W, H), (255, 255, 255))
    d = ImageDraw.Draw(sheet)
    title_f = font(26, 800)
    header_f = font(18, 800)
    cap_f = font(14, 650)
    small_f = font(12, 600)
    d.text((margin, 14), "Colour-blind check  —  Machado 2009", font=title_f, fill=(30, 30, 30))
    d.text(
        (margin, 44),
        "11 unique formats at 16 px and 48 px.  All 55 pairs scored with CIEDE2000 under Machado protan/deutan/tritan.  Colour is secondary to the badge text.",
        font=cap_f, fill=(80, 80, 80),
    )

    def composite_on(bg, frame):
        tmp = Image.new("RGBA", frame.size, bg + (255,))
        tmp.alpha_composite(frame.convert("RGBA"))
        return tmp.convert("RGB")

    y = title_h
    for kind, title in modes:
        d.rectangle((0, y, W, y + 30), fill=(240, 240, 240))
        d.text((margin, y + 5), title, font=header_f, fill=(30, 30, 30))
        y += 32
        for bg, bgname, bgfg in (
            ((255, 255, 255), "white", (40, 40, 40)),
            ((32, 32, 32), "#202020", (230, 230, 230)),
        ):
            block_h = 10 + 20 + 8 + 48 + 16
            d.rectangle((0, y, W, y + block_h), fill=bg)
            d.text((margin, y + 28), bgname, font=cap_f, fill=bgfg)
            # 16 px row
            for i, key in enumerate(keys):
                frame = _ico_frame(HERE / f"fmt-{key}.ico", 16)
                tile = apply_cvd_image(composite_on(bg, frame), kind)
                x = margin + label_w + i * (cell + gap) + (cell - 16) // 2
                sheet.paste(tile, (x, y + 10))
            # 48 px row
            for i, key in enumerate(keys):
                frame = _ico_frame(HERE / f"fmt-{key}.ico", 48)
                tile = apply_cvd_image(composite_on(bg, frame), kind)
                x = margin + label_w + i * (cell + gap) + (cell - 48) // 2
                sheet.paste(tile, (x, y + 10 + 20 + 8))
                tw = d.textlength(key, font=small_f)
                d.text(
                    (x + (48 - tw) / 2, y + 10 + 20 + 8 + 48 + 1),
                    key, font=small_f, fill=bgfg,
                )
            y += block_h + 8
        y += 8

    d.text((margin, y), "Lightness (CIE L*) of each format swatch and of confusable pairs", font=header_f, fill=(30, 30, 30))
    y += 28
    d.text((margin, y), "format", font=cap_f, fill=(80, 80, 80))
    d.text((margin + 160, y), "sRGB", font=cap_f, fill=(80, 80, 80))
    d.text((margin + 320, y), "L*", font=cap_f, fill=(80, 80, 80))
    y += 20
    for key in keys:
        col = FORMATS[key][1]
        d.text((margin, y), key, font=small_f, fill=(30, 30, 30))
        d.text((margin + 160, y), f"{col[0]}, {col[1]}, {col[2]}", font=small_f, fill=(30, 30, 30))
        d.text((margin + 320, y), f"{L_star(col):5.1f}", font=small_f, fill=(30, 30, 30))
        d.rectangle((margin + 400, y + 1, margin + 430, y + 14), fill=col)
        y += 18
    y += 12
    d.text((margin, y), "Worst remaining pairs  —  all 55 unique pairs, min CIEDE2000 across normal + 3 simulations", font=header_f, fill=(30, 30, 30))
    y += 26
    # column headers
    headers = [
        (margin, "pair"),
        (margin + 130, "prio"),
        (margin + 180, "worst"),
        (margin + 260, "ΔE00"),
        (margin + 330, "ΔE n/p/d/t"),
        (margin + 520, "ΔL* n/p/d/t"),
    ]
    for x, lab in headers:
        d.text((x, y), lab, font=cap_f, fill=(80, 80, 80))
    y += 18
    rows = all_cvd_pair_rows()
    for r in rows[:15]:
        fill = (30, 30, 30)
        d.text((margin, y), r["pair"], font=small_f, fill=fill)
        d.text((margin + 130, y), "Y" if r["priority"] else "—", font=small_f, fill=fill)
        d.text((margin + 180, y), r["worst_mode"], font=small_f, fill=fill)
        d.text((margin + 260, y), f"{r['worst_dE']:.1f}", font=small_f, fill=fill)
        d.text(
            (margin + 330, y),
            f"{r['dE_normal']:.1f} / {r['dE_protan']:.1f} / {r['dE_deutan']:.1f} / {r['dE_tritan']:.1f}",
            font=small_f, fill=fill,
        )
        d.text(
            (margin + 520, y),
            f"{r['dL_normal']:.1f} / {r['dL_protan']:.1f} / {r['dL_deutan']:.1f} / {r['dL_tritan']:.1f}",
            font=small_f, fill=fill,
        )
        y += 18
    return sheet



def make_preview_16() -> Image.Image:
    """Current 16 px (frozen ICO) vs hand-pixel variants.

    1× actual size on white and on #202020, then 8× nearest-neighbour zoom,
    for every format. Variants: stripe, solid (2×2 dot, no stripe), solid-lean.
    """
    keys = list(FORMATS.keys())
    variants = [
        ("current", "current  (soft)"),
        ("stripe", "V1  stripe"),
        ("solid", "V2  solid  2×2"),
        ("solid-lean", "V3  solid lean"),
    ]
    current_dir = HERE / "_qa" / "current-small"
    margin = 24
    W = 1280
    zoom = 8
    z = 16 * zoom  # 128
    title_h = 78
    # 1× sections: header + 15 rows
    row1 = 28
    sect1_h = 52 + len(keys) * row1 + 8
    # 8×: two formats per row, four 128 tiles + labels
    group_w = 70 + 4 * (z + 8)
    rows8 = (len(keys) + 1) // 2
    row8 = z + 28
    sect8_h = 36 + rows8 * row8 + 8
    H = title_h + 2 * sect1_h + 16 + 2 * sect8_h + margin
    sheet = Image.new("RGB", (W, H), (255, 255, 255))
    d = ImageDraw.Draw(sheet)
    title_f = font(26, 800)
    header_f = font(18, 800)
    cap_f = font(14, 650)
    small_f = font(12, 600)
    d.text((margin, 16), "16 px  —  current vs hand-pixel variants", font=title_f, fill=(30, 30, 30))
    d.text((margin, 44), "1× actual size and 8× nearest zoom, on white and #202020.", font=cap_f, fill=(80, 80, 80))
    d.text(
        (margin, 60),
        "V1  dark centre stripe.    V2  solid seed, crisp 2×2 format dot (two dots for split files).    "
        "V3  V2 with a 1 px left lean on the tip.    Chosen: V2 solid.",
        font=cap_f, fill=(80, 80, 80),
    )

    def load_current(key, size=16):
        path = current_dir / f"fmt-{key}_{size}.png"
        if path.exists():
            return Image.open(path).convert("RGBA")
        # Fallback: the old supersampled path is gone at 16; use a blank.
        return Image.new("RGBA", (size, size), (0, 0, 0, 0))

    def get_icon(key, variant):
        if variant == "current":
            return load_current(key)
        return render_pixel_icon(key, 16, variant=variant)

    def composite(icon, bg):
        tile = Image.new("RGBA", icon.size, bg + (255,))
        tile.alpha_composite(icon.convert("RGBA"))
        return tile.convert("RGB")

    y = title_h

    def paint_1x(bg, title, fg):
        nonlocal y
        h = 36 + len(keys) * row1 + 8
        d.rectangle((0, y, W, y + h), fill=bg)
        d.text((margin, y + 6), title, font=header_f, fill=fg)
        col0 = margin + 110
        for i, (_, lab) in enumerate(variants):
            d.text((col0 + i * 160, y + 30), lab, font=small_f, fill=fg)
        yy = y + 50
        for key in keys:
            d.text((margin, yy + 4), key, font=cap_f, fill=fg)
            for i, (var, _) in enumerate(variants):
                icon = get_icon(key, var)
                tile = composite(icon, bg)
                sheet.paste(tile, (col0 + i * 160, yy + 4))
            yy += row1
        y += h

    def paint_8x(bg, title, fg):
        nonlocal y
        h = 36 + rows8 * row8 + 8
        d.rectangle((0, y, W, y + h), fill=bg)
        d.text((margin, y + 8), title, font=header_f, fill=fg)
        yy = y + 36
        for r in range(rows8):
            for col, key in enumerate(keys[r * 2 : r * 2 + 2]):
                x0 = margin + col * (group_w + 20)
                d.text((x0, yy), key, font=cap_f, fill=fg)
                for i, (var, lab) in enumerate(variants):
                    icon = get_icon(key, var)
                    tile = composite(icon, bg).resize((z, z), Image.Resampling.NEAREST)
                    tx = x0 + 70 + i * (z + 8)
                    sheet.paste(tile, (tx, yy + 2))
                    tw = d.textlength(lab.split()[0] if var == "current" else var, font=small_f)
                    tag = "cur" if var == "current" else var
                    d.text((tx + (z - d.textlength(tag, font=small_f)) / 2, yy + z + 4), tag, font=small_f, fill=fg)
            yy += row8
        y += h

    paint_1x((255, 255, 255), "1×  actual size  —  white", (30, 30, 30))
    paint_1x((32, 32, 32), "1×  actual size  —  #202020", (230, 230, 230))
    y += 8
    paint_8x((255, 255, 255), "8×  nearest-neighbour  —  white", (30, 30, 30))
    paint_8x((32, 32, 32), "8×  nearest-neighbour  —  #202020", (230, 230, 230))
    return sheet


def make_preview_tilt() -> Image.Image:
    """Side-by-side current (0°) vs new tilt at 256, 48, 32 and 16 px."""
    keys = ("zip", "7z", "rar", "split-zip")
    margin = 28
    W = 1200
    # 256: two formats (zip, 7z) x two tilts = 4 * 256, too wide.
    # Show zip + 7z at 256 (4*256=1024). 48/32/16: all four keys, zoomed.
    header = 70
    row_256 = 256 + 28
    zoom_rows = ((48, 2), (32, 3), (16, 6))  # display 96
    H = margin + header + row_256 + 16 + 3 * (96 + 26) + margin
    sheet = Image.new("RGB", (W, H), (255, 255, 255))
    d = ImageDraw.Draw(sheet)
    title_f = font(26, 800)
    cap_f = font(15, 650)
    small_f = font(14, 600)
    d.text((margin, 16), "Tilt comparison  —  current 0°  vs  new", font=title_f, fill=(30, 30, 30))
    d.text(
        (margin, 46),
        "16 px stays upright (0°).  32 px is a 5° hint.  48 px and up lean 15°, tip toward the top-right.  Badge stays axis-aligned.",
        font=cap_f, fill=(80, 80, 80),
    )
    y = margin + header

    def paste_pair(key, size, x, y, display):
        for i, tilt in enumerate((0.0, tilt_deg_for(size))):
            icon = render_icon(key, size, tilt=tilt)
            tile = Image.new("RGBA", (size, size), (255, 255, 255, 255))
            tile.alpha_composite(icon.convert("RGBA"))
            if display != size:
                tile = tile.resize((display, display), Image.Resampling.NEAREST)
            sheet.paste(tile.convert("RGB"), (x + i * (display + 8), y))
        tag = f"{key}   0° | {tilt_deg_for(size):g}°"
        tw = d.textlength(tag, font=small_f)
        used = 2 * display + 8
        d.text((x + (used - tw) / 2, y + display + 3), tag, font=small_f, fill=(40, 40, 40))
        return used

    d.text((margin, y - 20), "256 px  (actual size)  —  zip and 7z", font=cap_f, fill=(40, 40, 40))
    x = margin
    for key in ("zip", "7z"):
        used = paste_pair(key, 256, x, y, 256)
        x += used + 24
    y += row_256 + 16

    for s, zoom in zoom_rows:
        disp = s * zoom
        d.text((margin, y), f"{s} px  (shown at {zoom}× nearest)", font=cap_f, fill=(40, 40, 40))
        x = margin + 260
        for key in keys:
            used = paste_pair(key, s, x, y, disp)
            x += used + 18
        y += disp + 26
    return sheet



def main():
    HERE.mkdir(parents=True, exist_ok=True)
    print("Generating format icons…")
    frames_by_key: dict[str, dict[int, Image.Image]] = {}
    for key in FORMATS:
        frames = {}
        for s in SIZES:
            frames[s] = render_icon(key, s)
        save_ico(frames, HERE / f"fmt-{key}.ico")
        frames[128].save(HERE / f"fmt-{key}-128.png")
        frames_by_key[key] = frames
        print(f"  {key:12s}  ico + 128.png")

    print("Extracting searching hamster…")
    export_hamster()

    print("Building preview sheet…")
    preview = make_preview(frames_by_key)
    dest = HERE / "preview.png"
    preview.save(dest, "PNG", optimize=True)
    print(f"  wrote {dest}  {preview.size[0]}x{preview.size[1]}")
    compact = make_preview_compact()
    cdest = HERE / "preview-compact.png"
    compact.save(cdest, "PNG", optimize=True)
    print(f"  wrote {cdest}  {compact.size[0]}x{compact.size[1]}")
    cvd = make_preview_cvd()
    vdest = HERE / "preview-cvd.png"
    cvd.save(vdest, "PNG", optimize=True)
    print(f"  wrote {vdest}  {cvd.size[0]}x{cvd.size[1]}")
    tilt_sheet = make_preview_tilt()
    tdest = HERE / "preview-tilt.png"
    tilt_sheet.save(tdest, "PNG", optimize=True)
    print(f"  wrote {tdest}  {tilt_sheet.size[0]}x{tilt_sheet.size[1]}")
    p16 = make_preview_16()
    p16dest = HERE / "preview-16.png"
    p16.save(p16dest, "PNG", optimize=True)
    print(f"  wrote {p16dest}  {p16.size[0]}x{p16.size[1]}")
    print(format_cvd_report())
    print("done.")


if __name__ == "__main__":
    main()
