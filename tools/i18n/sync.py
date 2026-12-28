#!/usr/bin/env python3
"""소스의 t!("...")/tr("...") 원문을 모아 lang/_keys.txt 와 각 언어 파일을 맞춘다.

* 이미 있는 줄은 순서와 개수를 그대로 둔다 (언어 파일은 줄 번호로 원문과 짝을 맞춘다).
* 소스에 새로 생긴 원문만 끝에 붙이고, 번역 자리에는 '-' 를 넣는다 (시험이 실패하니 번역해서 채울 것).
* 소스에서 사라진 원문은 지우지 않고 개수만 알려 준다. 지우려면 --prune (줄 번호가 바뀌므로 따로 커밋).
  예전 판은 소스 순서로 새로 만들고 못 찾은 원문을 버려서, 한 번 돌리면 2,900줄쯤이 지워지거나 옮겨졌다.
* --check: 아무것도 쓰지 않고, 새 원문이 있으면 1 로 끝난다.  --self-test: 임시 폴더에서 동작 시험.
"""
import re, sys, pathlib, tempfile

lit = r'"((?:[^"\\]|\\.)*)"'
pat = re.compile(r'(?:\bt!\(\s*|\btp!\(\s*|\btr\(\s*|\bpack\(\s*)' + lit)


def source_keys(root):
    keys = []
    for f in sorted((root / 'src').rglob('*.rs')):
        s = f.read_text(encoding='utf-8')
        # 시험 모듈 본문(#[cfg(test)] mod x { … })부터 잘라냄. '#[cfg(test)] mod x;' 같은 선언 한 줄은 자르지 않음 (그 때문에 키 224개가 빠졌음)
        m = re.search(r'#\[cfg\(test\)\]\s*mod\s+\w+\s*\{', s)
        if m: s = s[:m.start()]
        if f.name.endswith('_tests.rs'): s = ''
        keys += [m.group(1) for m in pat.finditer(s)]
    extra = root / 'tools/i18n/extra-keys.txt'
    if extra.exists():
        keys += [l for l in extra.read_text(encoding='utf-8').splitlines() if l and not l.startswith('#')]
    return keys

def rust_str(k):
    # t!("a\\b") / t!("a\n") / t!("Grok\u{00A0}Bot") 소스 조각을 실제 문장으로.
    # \" \\ \' 만 풀고, \n \t 는 언어 파일 이스케이프로 남긴다.
    # \u{XXXX} 는 실제 글자로 풀어, 목록의 붙임 공백 등과 같게 한다.
    k = re.sub(r'\\u\{([0-9a-fA-F]+)\}', lambda m: chr(int(m.group(1), 16)), k)
    return re.sub(r'\\([\\"\'])', r'\1', k)

def to_lang_line(s):
    # 언어 파일: 줄바꿈은 \n, 탭은 \t, 역슬래시는 \\  (i18n.rs unescape 와 맞춤)
    out = []
    i = 0
    while i < len(s):
        if s[i] == '\\' and i + 1 < len(s) and s[i + 1] in 'nt':
            out.append(s[i:i + 2])
            i += 2
        elif s[i] == '\\':
            out.append('\\\\')
            i += 1
        else:
            out.append(s[i])
            i += 1
    return ''.join(out)


def sync(root, write=True, prune=False):
    found, seen = [], set()
    for k in source_keys(root):
        k = to_lang_line(rust_str(k))
        if k not in seen and re.search('[가-힣]', k):
            seen.add(k); found.append(k)
    old = (root / 'lang/_keys.txt').read_text(encoding='utf-8').splitlines()
    old_set = set(old)
    added = [k for k in found if k not in old_set]
    unused = [i for i, k in enumerate(old) if k not in seen]
    keep = [i for i in range(len(old)) if not (prune and i in set(unused))]
    keys = [old[i] for i in keep] + added
    missing = 0
    files = {}
    for f in sorted((root / 'lang').glob('*.txt')):
        if f.name.startswith('_'): continue
        tr = f.read_text(encoding='utf-8').splitlines()
        tr += ['-'] * (len(old) - len(tr))  # 짧은 파일은 '-' 로 채움 (예전 판이 자른 파일)
        out = [tr[i] for i in keep] + ['-'] * len(added)
        missing += out.count('-')
        files[f] = out
    if write:
        for f, out in files.items():
            f.write_text('\n'.join(out) + '\n', encoding='utf-8')
        (root / 'lang/_keys.txt').write_text('\n'.join(keys) + '\n', encoding='utf-8')
    return {'keys': len(keys), 'added': added, 'unused': len(unused), 'pruned': len(old) - len(keep), 'missing': missing}


def self_test():
    with tempfile.TemporaryDirectory() as d:
        r = pathlib.Path(d)
        (r / 'src').mkdir(); (r / 'lang').mkdir()
        (r / 'src/a.rs').write_text('fn f(){ t!("둘"); t!("새 줄"); t!("하나"); }\n#[cfg(test)]\nmod tests { fn g(){ t!("시험 글"); } }\n', encoding='utf-8')
        (r / 'lang/_keys.txt').write_text('하나\n둘\n옛 글\n', encoding='utf-8')
        (r / 'lang/en.txt').write_text('one\ntwo\nold\n', encoding='utf-8')
        st = sync(r)
        assert (r / 'lang/_keys.txt').read_text(encoding='utf-8').splitlines() == ['하나', '둘', '옛 글', '새 줄'], '순서·개수가 바뀜'
        assert (r / 'lang/en.txt').read_text(encoding='utf-8').splitlines() == ['one', 'two', 'old', '-'], '번역 짝이 어긋남'
        assert st['added'] == ['새 줄'] and st['unused'] == 1, st
        again = sync(r)
        assert again['added'] == [] and (r / 'lang/_keys.txt').read_text(encoding='utf-8').count('\n') == 4, '두 번 돌리면 그대로여야 함'
        sync(r, prune=True)
        assert (r / 'lang/_keys.txt').read_text(encoding='utf-8').splitlines() == ['하나', '둘', '새 줄']
        assert (r / 'lang/en.txt').read_text(encoding='utf-8').splitlines() == ['one', 'two', '-']
    # 소스의 \u{00A0} 는 목록에 이미 있는 붙임 공백과 같은 글자로 본다 (정보 창 제작 표기).
    with tempfile.TemporaryDirectory() as d:
        r = pathlib.Path(d)
        (r / 'src').mkdir(); (r / 'lang').mkdir()
        (r / 'src/a.rs').write_text('fn f(){ t!("기획 Grok\\u{00A0}Bot"); }\n', encoding='utf-8')
        nbsp = '\u00a0'
        (r / 'lang/_keys.txt').write_text('기획 Grok' + nbsp + 'Bot\n', encoding='utf-8')
        (r / 'lang/en.txt').write_text('Planned Grok' + nbsp + 'Bot\n', encoding='utf-8')
        st = sync(r)
        assert st['added'] == [] and st['unused'] == 0, st
        assert (r / 'lang/_keys.txt').read_text(encoding='utf-8') == '기획 Grok' + nbsp + 'Bot\n', '번역 목록을 바꾸면 안 됨'
        assert (r / 'lang/en.txt').read_text(encoding='utf-8') == 'Planned Grok' + nbsp + 'Bot\n', '번역 문구를 바꾸면 안 됨'

    print('self-test ok')


if __name__ == '__main__':
    root = pathlib.Path(__file__).resolve().parents[2]
    if '--self-test' in sys.argv:
        self_test(); sys.exit(0)
    check = '--check' in sys.argv
    st = sync(root, write=not check, prune='--prune' in sys.argv)
    print(st['keys'], 'keys;', len(st['added']), 'added;', st['missing'], 'untranslated lines (-);', st['unused'], 'unused (kept)' if not st['pruned'] else 'unused', '; pruned', st['pruned'])
    for k in st['added']:
        print('  new:', k)
    if check and st['added']:
        sys.exit(1)
