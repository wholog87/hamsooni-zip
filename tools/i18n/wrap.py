#!/usr/bin/env python3
"""한국어 문자열 리터럴을 t!(...) 로 감싼다 (format! 은 t!(.., 이름 = 값) 로). 한 번만 돌리는 변환기.
사용: wrap.py 파일...   (#[cfg(test)] 아래, 주석, const/static, 다른 매크로 안은 건드리지 않음)"""
import re, sys
HANGUL = re.compile('[\uac00-\ud7a3]')
SKIP_MACROS = ('println!', 'eprintln!', 'print!', 'eprint!', 'write!', 'writeln!', 'panic!', 'assert!', 'assert_eq!', 'assert_ne!', 'unreachable!', 'debug_assert!', 'matches!', 'include_str!', 't!', 'concat!', 'env!')

def scan_string(src, i):
    # src[i] == '"' ; return end index (exclusive)
    j = i + 1
    while j < len(src):
        c = src[j]
        if c == '\\': j += 2; continue
        if c == '"': return j + 1
        j += 1
    raise ValueError('unterminated')

def split_args(src, i):
    """src[i] is just after the literal inside macro parens. returns (list of arg strings, index of closing paren)"""
    args, depth, cur, j = [], 0, '', i
    while j < len(src):
        c = src[j]
        if c == '"':
            e = scan_string(src, j); cur += src[j:e]; j = e; continue
        if c == "'" and re.match(r"'(\\.|[^\\'])'", src[j:j+4]):
            m = re.match(r"'(\\.|[^\\'])'", src[j:]); cur += m.group(0); j += len(m.group(0)); continue
        if c in '([{': depth += 1
        elif c in ')]}':
            if depth == 0:
                if cur.strip(): args.append(cur.strip())
                return args, j
            depth -= 1
        elif c == ',' and depth == 0:
            if cur.strip(): args.append(cur.strip())
            cur = ''; j += 1; continue
        cur += c; j += 1
    raise ValueError('no close')

PH = re.compile(r'\{\{|\}\}|\{([^{}]*)\}')

def convert_format(lit, args):
    named = {}
    pos = []
    for a in args:
        m = re.match(r'^([A-Za-z_][A-Za-z0-9_]*)\s*=(?!=)\s*(.*)$', a, re.S)
        if m: named[m.group(1)] = m.group(2)
        else: pos.append(a)
    out_args = {}
    nextpos = [0]
    def rep(m):
        if m.group(0) in ('{{', '}}'): return m.group(0)
        inner = m.group(1)
        name, _, spec = inner.partition(':')
        name = name.strip()
        if name == '':
            idx = nextpos[0]; nextpos[0] += 1; key = f'a{idx}'; expr = pos[idx]
        elif name.isdigit():
            idx = int(name); key = f'a{idx}'; expr = pos[idx]
        else:
            key = name; expr = named.get(name, name)
        if spec:
            k2 = key if key not in out_args else key + '_f'
            out_args[k2] = f'format!("{{:{spec}}}", {expr})'
            return '{' + k2 + '}'
        out_args.setdefault(key, expr)
        return '{' + key + '}'
    body = lit[1:-1]
    new = PH.sub(rep, body)
    new = new.replace('{{', '{').replace('}}', '}') if not out_args else new
    if not out_args:
        return f't!("{new}").to_string()'
    al = ', '.join(f'{k} = {v}' for k, v in out_args.items())
    return f't!("{new}", {al})'

def process(src):
    out, i, n = [], 0, len(src)
    test_at = src.find('#[cfg(test)]')
    if test_at < 0: test_at = n
    while i < n:
        if i >= test_at:
            out.append(src[i:]); break
        c = src[i]
        if src.startswith('//', i):
            e = src.find('\n', i); e = n if e < 0 else e
            out.append(src[i:e]); i = e; continue
        if src.startswith('/*', i):
            e = src.find('*/', i) + 2; out.append(src[i:e]); i = e; continue
        if c == 'r' and re.match(r'r#*"', src[i:i+4]) and not re.match(r'[A-Za-z0-9_]', src[i-1:i] or ' '):
            m = re.match(r'r(#*)"', src[i:]); hashes = m.group(1)
            e = src.find('"' + hashes, i + len(m.group(0))) + 1 + len(hashes)
            out.append(src[i:e]); i = e; continue
        if c == "'":
            m = re.match(r"'(\\.|[^\\'])'", src[i:i+4])
            if m: out.append(m.group(0)); i += len(m.group(0)); continue
        if c == '"':
            e = scan_string(src, i); lit = src[i:e]
            if not HANGUL.search(lit):
                out.append(lit); i = e; continue
            before = ''.join(out)
            line_start = before.rfind('\n') + 1
            line = before[line_start:]
            if re.match(r'\s*(pub(\([a-z]+\))?\s+)?(const|static)\b', line) or '=>' in src[e:e+4] and re.search(r'^\s*(\||)\s*$', line):
                out.append(lit); i = e; continue
            mm = re.search(r'([A-Za-z_][A-Za-z0-9_]*!)\s*\(\s*$', before[-60:])
            if mm and mm.group(1) == 'format!':
                args, close = split_args(src, e)
                if args and src[e:].lstrip().startswith(','):
                    pass
                # remove 'format!(' from out
                k = before.rfind('format!')
                out = [before[:k]]
                out.append(convert_format(lit, args))
                i = close + 1; continue
            if mm and mm.group(1) in SKIP_MACROS or (mm and mm.group(1) != 'format!'):
                out.append(lit); i = e; continue
            out.append(f't!({lit})'); i = e; continue
        out.append(c); i += 1
    return ''.join(out)

for f in sys.argv[1:]:
    s = open(f, encoding='utf-8').read()
    r = process(s)
    if r != s:
        open(f, 'w', encoding='utf-8').write(r)
        print('changed', f)
