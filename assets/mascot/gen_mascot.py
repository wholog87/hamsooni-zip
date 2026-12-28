#!/usr/bin/env python3
"""햄순이 도트 마스코트 생성기: 32x32 마스터 + 손으로 다듬은 16x16 → PNG/RGBA/ICO/미리보기."""
import math, struct, zlib, sys, pathlib
from PIL import Image

HERE = pathlib.Path(__file__).parent
PAL = {
    'O': (84, 52, 44),     # 외곽선(진한 갈색)
    'o': (243, 168, 78),   # 털(주황 골드)
    'd': (219, 133, 52),   # 털 그림자
    'c': (255, 226, 178),  # 크림
    'w': (255, 249, 238),  # 흰색 털
    'p': (255, 150, 178),  # 귀 안쪽/볼터치
    'n': (240, 98, 138),   # 코
    'k': (46, 30, 36),     # 눈
    'h': (255, 255, 255),  # 눈 하이라이트
    'r': (255, 105, 160),  # 리본
    'R': (214, 60, 118),   # 리본 그림자/매듭
    'L': (255, 190, 214),  # 리본 하이라이트
    's': (120, 84, 60),    # 해바라기씨
    'S': (222, 200, 160),  # 씨 줄무늬
    'l': (255, 203, 130),  # 털 하이라이트
}

def blank(n=32): return [['.'] * n for _ in range(n)]

def ell(cx, cy, rx, ry):
    def m(x, y):
        return ((x + .5 - cx) / rx) ** 2 + ((y + .5 - cy) / ry) ** 2 <= 1.0
    return m

def union(*ms): return lambda x, y: any(m(x, y) for m in ms)

def paint(g, mask, fill, outline='O', ring=True):
    n = len(g)
    inside = {(x, y) for y in range(n) for x in range(n) if mask(x, y)}
    if ring:
        for (x, y) in inside:
            for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                q = (x + dx, y + dy)
                if q not in inside and 0 <= q[0] < n and 0 <= q[1] < n:
                    g[q[1]][q[0]] = outline
    for (x, y) in inside:
        g[y][x] = fill if isinstance(fill, str) else fill(x, y)

def put(g, pts, ch):
    for x, y in pts: g[y][x] = ch

def mirror(g, pts, ch):
    n = len(g)
    for x, y in pts:
        g[y][x] = ch
        g[y][n - 1 - x] = ch

def build32():
    g = blank(32)
    # 1) 귀: 머리 위쪽 양옆의 작고 동그란 귀 (안쪽 분홍)
    for cx in (7.5, 24.5):
        paint(g, ell(cx, 5.8, 3.4, 3.4), 'o')
        paint(g, ell(cx, 6.3, 1.7, 1.8), 'p', ring=False)
    # 2) 몸통: 통통한 배(서양배 모양)
    paint(g, ell(15.5, 24.3, 10.4, 6.3), 'o')
    # 3) 머리 + 볼주머니: 정수리보다 양볼이 훨씬 넓다
    head = union(ell(15.5, 11.3, 9.8, 6.9), ell(7.6, 15.6, 6.4, 5.4), ell(23.4, 15.6, 6.4, 5.4), ell(15.5, 16.2, 10.5, 4.6))
    paint(g, head, 'o')
    # 4) 하얀 주둥이 + 하얀 볼 (위쪽은 주황 털)
    white = union(ell(15.5, 17.6, 6.4, 3.9), ell(8.2, 18.2, 4.9, 3.5), ell(22.8, 18.2, 4.9, 3.5))
    for y in range(32):
        for x in range(32):
            if white(x, y) and head(x, y): g[y][x] = 'w'
    # 5) 배(하얀)
    belly = ell(15.5, 25.6, 5.8, 3.9)
    for y in range(32):
        for x in range(32):
            if belly(x, y) and g[y][x] == 'o' and y > 22: g[y][x] = 'w'
    # 6) 발 (아래 양쪽 작게)
    for cx in (9.5, 21.5):
        paint(g, ell(cx, 29.2, 3.0, 1.6), 'c')
    # 7) 얼굴
    mirror(g, [(9, 11), (10, 11), (9, 12), (10, 12), (9, 13), (10, 13)], 'k')   # 눈(2x3 점)
    mirror(g, [(9, 11)], 'h')                                                    # 눈 하이라이트
    mirror(g, [(9, 12)], 'h') if False else None
    mirror(g, [(5, 15), (6, 15), (7, 15), (5, 16), (6, 16), (7, 16)], 'p')       # 볼터치
    put(g, [(15, 14), (16, 14)], 'n')                                           # 코
    put(g, [(15, 15), (16, 15)], 'O')                                           # 인중
    put(g, [(13, 16), (14, 16), (17, 16), (18, 16)], 'O')                       # 입
    put(g, [(10, 6), (11, 6)], 'l')                    # 정수리 하이라이트
    # 8) 해바라기씨 + 앞발
    seed = ['.OO.', 'OsSO', 'OsSO', 'OsSO', '.OO.']
    for dy, row in enumerate(seed):
        for dx, ch in enumerate(row):
            if ch != '.': g[20 + dy][14 + dx] = ch
    for cx in (11.5, 19.5):
        paint(g, ell(cx, 22.6, 2.2, 1.9), 'c')
    # 9) 리본 (머리 위 오른쪽)
    bow = [
        '.OOO...OOO.',
        'OrLrO.OrrrO',
        'OrrrOOOrrRO',
        'OrrRRRRRrRO',
        'OrrrOOOrrRO',
        'OrrrO.OrrrO',
        '.OOO...OOO.',
    ]
    ox, oy = 15, 0
    for dy, row in enumerate(bow):
        for dx, ch in enumerate(row):
            if ch != '.': g[oy + dy][ox + dx] = ch
    return g

def build16():
    """16x16: 작은 아이콘용으로 처음부터 손으로 찍은 단순 버전 (줄 단위로 외곽선 범위만 지정)."""
    g = blank(16)
    def span(y, l, r, fill='o'):          # l..r 가 외곽선, 안쪽은 fill
        for x in range(l, r + 1):
            g[y][x] = 'O' if x in (l, r) else fill
    def hline(y, l, r, ch='O'):
        for x in range(l, r + 1): g[y][x] = ch
    # 왼쪽 귀 (분홍 안쪽)
    put(g, [(2, 1), (3, 1)], 'O')
    put(g, [(1, 2), (4, 2), (1, 3), (4, 3)], 'O'); put(g, [(2, 2), (3, 2), (2, 3), (3, 3)], 'p')
    # 머리 (정수리 좁게 → 볼 넓게)
    hline(3, 5, 8)
    span(4, 2, 13); span(5, 1, 14)
    for y in (6, 7, 8): span(y, 0, 15)
    span(9, 0, 15); span(10, 1, 14)
    # 하얀 주둥이/볼
    hline(8, 6, 9, 'w'); hline(9, 2, 13, 'w'); hline(10, 3, 12, 'w')
    # 몸 (머리보다 좁게)
    span(11, 3, 12); span(12, 3, 12); span(13, 3, 12); span(14, 3, 12); hline(15, 4, 11)
    hline(11, 6, 9, 'w'); hline(12, 6, 9, 'w'); hline(13, 6, 9, 'w'); hline(14, 6, 9, 'w')
    # 발
    put(g, [(4, 14), (5, 14), (10, 14), (11, 14)], 'c')
    # 앞발 + 해바라기씨
    put(g, [(5, 12), (6, 12), (5, 13), (6, 13), (9, 12), (10, 12), (9, 13), (10, 13)], 'c')
    put(g, [(7, 11), (7, 12), (7, 13)], 's'); put(g, [(8, 11), (8, 12), (8, 13)], 'S')
    # 얼굴: 눈(2x2, 왼쪽 위 하이라이트), 코, 볼터치
    for ex in (3, 11):
        put(g, [(ex, 6), (ex + 1, 6), (ex, 7), (ex + 1, 7)], 'k'); g[6][ex] = 'h'
    put(g, [(7, 8), (8, 8)], 'n')
    put(g, [(2, 8), (13, 8)], 'p'); put(g, [(3, 9), (12, 9)], 'p')
    # 오른쪽 귀 자리에 분홍 리본
    put(g, [(9, 0), (10, 0), (12, 0), (13, 0), (8, 1), (11, 1), (14, 1), (8, 2), (14, 2), (9, 3), (10, 3), (12, 3), (13, 3)], 'O')
    put(g, [(9, 1), (10, 1), (12, 1), (13, 1), (9, 2), (10, 2), (12, 2), (13, 2)], 'r')
    put(g, [(11, 2), (11, 3)], 'R'); put(g, [(9, 1)], 'L')
    return g

def render(g, scale, bg=None):
    n = len(g)
    im = Image.new('RGBA', (n, n), (0, 0, 0, 0))
    for y in range(n):
        for x in range(n):
            c = g[y][x]
            if c != '.': im.putpixel((x, y), PAL[c] + (255,))
    im = im.resize((n * scale, n * scale), Image.NEAREST)
    if bg:
        b = Image.new('RGBA', im.size, bg + (255,)); b.alpha_composite(im); return b
    return im

def to_image(g):
    n = len(g)
    im = Image.new('RGBA', (n, n), (0, 0, 0, 0))
    for y in range(n):
        for x in range(n):
            if g[y][x] != '.': im.putpixel((x, y), PAL[g[y][x]] + (255,))
    return im

def up(im, size):
    return im.resize((size, size), Image.NEAREST)          # 항상 최근접 이웃 → 도트가 뭉개지지 않음

def ico_bytes(images):
    """images: [(size, RGBA Image)] → .ico 바이트. 64 미만은 BMP(DIB), 64 이상은 PNG 로 저장."""
    import io
    blobs = []
    for size, im in images:
        if size >= 64:
            b = io.BytesIO(); im.save(b, 'PNG'); blobs.append((size, b.getvalue()))
        else:
            px = im.load(); rows = []
            for y in range(size - 1, -1, -1):
                rows.append(b''.join(bytes((px[x, y][2], px[x, y][1], px[x, y][0], px[x, y][3])) for x in range(size)))
            mask_row = ((size + 31) // 32) * 4
            hdr = struct.pack('<IiiHHIIiiII', 40, size, size * 2, 1, 32, 0, 0, 0, 0, 0, 0)
            blobs.append((size, hdr + b''.join(rows) + bytes(mask_row * size)))
    out = struct.pack('<HHH', 0, 1, len(blobs)); off = 6 + 16 * len(blobs); body = b''
    for size, data in blobs:
        out += struct.pack('<BBBBHHII', 0 if size >= 256 else size, 0 if size >= 256 else size, 0, 0, 1, 32, len(data), off + len(body))
        body += data
    return out + body

ICO_SIZES = (16, 24, 32, 48, 64, 128, 256)

def main():
    m32 = to_image(build32()); m16 = to_image(build16())
    (HERE / 'hamster32.txt').write_text('\n'.join(''.join(r) for r in build32()) + '\n')
    (HERE / 'hamster16.txt').write_text('\n'.join(''.join(r) for r in build16()) + '\n')
    m32.save(HERE / 'hamster32.png'); m16.save(HERE / 'hamster16.png')
    (HERE / 'hamster32.rgba').write_bytes(m32.tobytes()); (HERE / 'hamster16.rgba').write_bytes(m16.tobytes())
    imgs = []
    for sz in ICO_SIZES:
        src = m16 if sz <= 24 else m32          # 16/24 는 손으로 다듬은 16px, 그 이상은 32px 마스터
        imgs.append((sz, up(src, sz)))
    (HERE / 'hamsooni.ico').write_bytes(ico_bytes(imgs))
    # ---- 미리보기 ----
    pv = HERE.parent / 'preview'; pv.mkdir(exist_ok=True)
    LIGHT, DARK = (247, 244, 249), (30, 27, 34)
    def on(bg, im):
        b = Image.new('RGBA', im.size, bg + (255,)); b.alpha_composite(im); return b
    for name, bg in (('light', LIGHT), ('dark', DARK)):
        on(bg, up(m32, 256)).save(pv / f'hamster_32_x8_{name}.png')
        on(bg, up(m16, 256)).save(pv / f'hamster_16_x16_{name}.png')
    # 큰 아이콘 (밝은 배경, 256px 아이콘 그대로)
    on(LIGHT, imgs[-1][1]).save(pv / 'icon_256_light.png')
    # 아이콘 크기별 시트
    sheet = Image.new('RGBA', (16 + sum(s + 16 for s in ICO_SIZES), 256 + 32), LIGHT + (255,))
    x = 16
    for sz, im in imgs:
        sheet.alpha_composite(im, (x, 16)); x += sz + 16
    sheet.save(pv / 'icon_sizes_light.png')
    dsheet = Image.new('RGBA', sheet.size, DARK + (255,)); x = 16
    for sz, im in imgs:
        dsheet.alpha_composite(im, (x, 16)); x += sz + 16
    dsheet.save(pv / 'icon_sizes_dark.png')
    print('ok', HERE / 'hamsooni.ico', (HERE / 'hamsooni.ico').stat().st_size)

if __name__ == '__main__':
    main()
