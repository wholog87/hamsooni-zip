#!/usr/bin/env python3
"""t!("...") / tr("...") 키와 const 라벨을 모아 tools/i18n/keys.txt 로 (한 줄에 하나, \\n 이스케이프)."""
import re, pathlib, sys
root = pathlib.Path(__file__).resolve().parents[2]
keys = []
lit = r'"((?:[^"\\]|\\.)*)"'
pat = re.compile(r'(?:\bt!\(\s*|\btr\(\s*)' + lit)
for f in sorted((root / 'src').rglob('*.rs')):
    s = f.read_text(encoding='utf-8')
    cut = s.find('#[cfg(test)]')
    if cut >= 0: s = s[:cut]
    for m in pat.finditer(s):
        keys.append(m.group(1))
extra = (root / 'tools/i18n/extra-keys.txt')
if extra.exists():
    keys += [l for l in extra.read_text(encoding='utf-8').splitlines() if l and not l.startswith('#')]
seen, out = set(), []
for k in keys:
    k = k.replace('\\"', '"').replace("\\'", "'")
    if k not in seen and re.search('[가-힣]', k):
        seen.add(k); out.append(k)
(root / 'tools/i18n/keys.txt').write_text('\n'.join(out) + '\n', encoding='utf-8')
print(len(out), 'keys,', sum(len(k) for k in out), 'chars')
