#!/usr/bin/env python3
"""Compare UI layout per language against the Korean baseline.

Input: HZ_UI_AUDIT report files (any number; each line starts with lang, size, ppp, scene).
For every scene and window, versus Korean at the same font size and scale:
  ROWS   two or more extra rows of clickable things (buttons wrapped or pushed down)
  GROW   window grew more than the limit
  INFO   number of clickable things differs (a scroll bar or a hint appeared); listed, not a failure
Windows are paired with the Korean window of the nearest size.
  CLIP / OFFSCREEN / OVERLAP  text problems from the audit itself (when Korean has the same, it is a note)
Writes a TSV of problems and a scene x language table (OK or problem kinds).
usage: layout-compare.py OUT_DIR REPORT...
"""
import collections, sys, os

GROW = 1.20
ROWS = 2


def rect(s):
    a, b = s.rsplit('-', 1)
    x0, y0 = map(float, a.split(','))
    x1, y1 = map(float, b.split(','))
    return x0, y0, x1, y1


def main():
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    wins = collections.defaultdict(list)
    text = collections.defaultdict(list)
    langs = set()
    scenes = []
    for f in sys.argv[2:]:
        for line in open(f, encoding='utf-8', errors='replace'):
            p = line.rstrip('\n').split('\t')
            if len(p) < 5 or p[0] == 'DONE':
                continue
            lang, size, ppp, scene, kind = p[:5]
            langs.add(lang)
            key = (size, ppp, scene)
            if scene not in scenes:
                scenes.append(scene)
            if kind == 'WIDGETS':
                w, h = map(float, p[6].split('x'))
                n = int(p[7][2:])
                rows = int(p[8][5:])
                rs = [rect(x) for x in p[9].split(' ')] if len(p) > 9 and p[9] else []
                wins[(lang,) + key].append((w, h, n, rows, rs))
            elif kind in ('CLIP', 'OFFSCREEN', 'OVERLAP'):
                text[(lang,) + key].append((kind, ' '.join(p[5:])[:120]))
    probs = []
    notes = []
    cell = collections.defaultdict(set)
    keys = sorted({k[1:] for k in wins} | {k[1:] for k in text})
    for lang in sorted(langs):
        for key in keys:
            base = sorted(wins.get(('ko',) + key, []), key=lambda x: -x[0] * x[1])
            mine = sorted(wins.get((lang,) + key, []), key=lambda x: -x[0] * x[1])
            scene = key[2]
            ko_kinds = {k for k, _ in text.get(('ko',) + key, [])}
            for kind, msg in text.get((lang,) + key, []):
                if lang != 'ko' and kind in ko_kinds:
                    notes.append((lang, *key, 'SAME-AS-KO', kind + ' ' + msg))
                    continue
                probs.append((lang, *key, kind, msg))
                cell[(scene, lang)].add(kind)
            if lang == 'ko':
                continue
            used = set()
            for i, m in enumerate(mine):
                cand = [(abs(b[0] - m[0]) + abs(b[1] - m[1]), j) for j, b in enumerate(base) if j not in used]
                if not cand:
                    continue
                _, j = min(cand)
                used.add(j)
                b = base[j]
                info = []
                if m[2] != b[2]:
                    info.append(f'count {b[2]}->{m[2]}')
                if m[3] >= b[3] + ROWS:
                    probs.append((lang, *key, 'ROWS', f'{m[0]:.0f}x{m[1]:.0f} rows {b[3]} -> {m[3]}'))
                    cell[(scene, lang)].add('ROWS')
                if m[0] > b[0] * GROW + 1 or m[1] > b[1] * GROW + 1:
                    probs.append((lang, *key, 'GROW', f'{b[0]:.0f}x{b[1]:.0f} -> {m[0]:.0f}x{m[1]:.0f}'))
                    cell[(scene, lang)].add('GROW')
                if info:
                    notes.append((lang, *key, 'INFO', f'{m[0]:.0f}x{m[1]:.0f} ' + ' '.join(info)))

    with open(os.path.join(out, 'layout-problems.tsv'), 'w', encoding='utf-8') as f:
        f.write('lang\tsize\tppp\tscene\tkind\tdetail\n')
        for p in probs:
            f.write('\t'.join(map(str, p)) + '\n')
    with open(os.path.join(out, 'layout-notes.tsv'), 'w', encoding='utf-8') as f:
        for p in notes:
            f.write('\t'.join(map(str, p)) + '\n')
    ls = sorted(langs, key=lambda x: (x != 'ko', x))
    with open(os.path.join(out, 'layout-table.tsv'), 'w', encoding='utf-8') as f:
        f.write('scene\t' + '\t'.join(ls) + '\n')
        for s in scenes:
            f.write(s + '\t' + '\t'.join(','.join(sorted(cell[(s, l)])) or 'OK' for l in ls) + '\n')
    kinds = collections.Counter(p[4] for p in probs)
    print('problems', len(probs), dict(kinds))


if __name__ == '__main__':
    main()
