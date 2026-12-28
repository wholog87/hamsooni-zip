#!/usr/bin/env python3
"""'@원문' 다음 줄들에 '언어코드 번역' 을 적은 파일을 lang/*.txt 의 '-' 자리에 채운다."""
import sys, pathlib
root = pathlib.Path(__file__).resolve().parents[2]
keys = (root / 'lang/_keys.txt').read_text(encoding='utf-8').splitlines()
tr = {}
cur = None
for path in sys.argv[1:]:
    for line in pathlib.Path(path).read_text(encoding='utf-8').splitlines():
        if line.startswith('@'):
            cur = line[1:]; tr.setdefault(cur, {})
        elif line.strip() and cur is not None:
            code, text = line.split(' ', 1)
            tr[cur][code] = text
missing = []
for f in sorted((root / 'lang').glob('*.txt')):
    if f.name.startswith('_'): continue
    code = f.stem
    lines = f.read_text(encoding='utf-8').splitlines()
    for i, k in enumerate(keys):
        if k in tr and code in tr[k]:
            lines[i] = tr[k][code]
        elif lines[i] == '-':
            missing.append((code, k))
    f.write_text('\n'.join(lines) + '\n', encoding='utf-8')
unknown = [k for k in tr if k not in keys]
print('unknown keys:', unknown)
print('still missing:', len(missing)); [print(' ', c, k) for c, k in missing[:20]]
