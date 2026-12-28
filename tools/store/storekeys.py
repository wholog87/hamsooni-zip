#!/usr/bin/env python3
"""스토어판 글 정리용 도구 모음.
- 포터블 전용 파일(PORTABLE_FILES)에서만 쓰는 원문 = 스토어판에서 뺄 원문 (lang/_store_drop.txt)
- 스토어 exe 에 있으면 안 되는 말 (금지 패턴, 허용 목록은 tools/store/allow-keys.txt)
쓰는 법: storekeys.py gen        → lang/_store_drop.txt 를 다시 만든다
        storekeys.py check-list → 저장소의 목록이 최신인지 (아니면 실패)
        storekeys.py scan       → 스토어판 화면에 남아 있는 금지 패턴 원문을 보여 준다"""
import importlib.util, pathlib, re, sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
# 원문은 lang/_keys.txt 를 만드는 tools/i18n/sync.py 와 같은 방식으로 맞춘다 (역슬래시·줄바꿈 표기가 달라 목록이 낡아 보이던 것)
_spec = importlib.util.spec_from_file_location("hz_i18n_sync", ROOT / "tools/i18n/sync.py")
_sync = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_sync)
# 이 파일들은 포터블판에서만 컴파일된다 (`store` 기능이 켜지면 빠짐). 여기서만 쓰는 원문은 스토어 exe 의 언어 표에서도 빠진다.
PORTABLE_FILES = [
    "src/desktop/portable.rs",
    "src/desktop/portable/intent.rs",
    "src/cli/portable.rs",
    "src/win11menu.rs",
    "src/newhome.rs",
    "src/app/install_ui.rs",
    "src/app/newhome_ui.rs",
    "src/app/moved_ui.rs",
]
# 스토어판 화면에 나오면 안 되는 말 (한국어 원문에서 찾는다)
FORBIDDEN = [
    r"설치하기", r"무설치", r"포터블", r"전체 설치", r"부분 설치", r"설치 옵션", r"프로그램 설치", r"설치됨", r"미설치",
    r"설치된 복사본", r"설치한 복사본", r"설치된 햄순이", r"설치한 햄순이", r"설치 폴더", r"다시 설치",
    r"스마트스크린", r"SmartScreen", r"PC 보호", r"새 집", r"GitHub", r"릴리스", r"완전 제거",
    r"시작 프로그램", r"위치가 바뀐", r"지금 위치로", r"윈도우 11 새 메뉴", r"더 많은 옵션 표시", r"코드 서명", r"서명이 없는", r"서명된",
    r"연결 해제", r"파일 연결을 바꾸", r"형식 연결", r"파일 연결·설치", r"설치·연결",
    r"다운로드」 폴더에 있어요", r"임시 폴더에 있어요", r"exe 를 옮기",
]
LIT = r'"((?:[^"\\]|\\.)*)"'
PAT = re.compile(r'(?:\bt!\(\s*|\btr\(\s*)' + LIT)


def keys_of(path):
    s = path.read_text(encoding="utf-8")
    m = re.search(r"#\[cfg\(test\)\]\s*mod\s+\w+\s*\{", s)
    if m:
        s = s[: m.start()]
    if path.name.endswith("_tests.rs"):
        return []
    out = []
    for m in PAT.finditer(s):
        k = _sync.to_lang_line(_sync.rust_str(m.group(1)))
        if re.search("[가-힣]", k):
            out.append(k)
    return out


def drop_keys():
    portable = {ROOT / f for f in PORTABLE_FILES}
    inp, other = set(), set()
    for f in sorted((ROOT / "src").rglob("*.rs")):
        (inp if f in portable else other).update(keys_of(f))
    return sorted(inp - other)


def store_visible_keys():
    drop = set(drop_keys())
    allk = (ROOT / "lang/_keys.txt").read_text(encoding="utf-8").splitlines()
    return [k for k in allk if k not in drop]


def forbidden_hits():
    allow = set()
    p = ROOT / "tools/store/allow-keys.txt"
    if p.exists():
        allow = {l for l in p.read_text(encoding="utf-8").splitlines() if l and not l.startswith("#")}
    rx = re.compile("|".join(FORBIDDEN))
    return [k for k in store_visible_keys() if rx.search(k) and k not in allow]


def help_store_lines(code="ko"):
    """스토어판 도움말(해당 언어)에 남는 줄"""
    out = []
    for line in (ROOT / f"help/{code}.txt").read_text(encoding="utf-8").split("\n"):
        if line.startswith("%portable "):
            continue
        out.append(line[len("%store "):] if line.startswith("%store ") else line)
    return out


def help_hits():
    rx = re.compile("|".join(FORBIDDEN))
    allow = {"설치된 백신", "앱을 지우고 다시 설치"}
    return [(i + 1, l[:140]) for i, l in enumerate(help_store_lines()) if rx.search(l) and not any(a in l for a in allow)]


def main():
    cmd = sys.argv[1] if len(sys.argv) > 1 else "gen"
    out = ROOT / "lang/_store_drop.txt"
    if cmd == "gen":
        out.write_text("\n".join(drop_keys()) + "\n", encoding="utf-8")
        print(len(drop_keys()), "keys ->", out)
    elif cmd == "check-list":
        cur = out.read_text(encoding="utf-8").splitlines() if out.exists() else []
        if cur != drop_keys():
            print("lang/_store_drop.txt 가 낡았어요: python3 tools/store/storekeys.py gen")
            sys.exit(1)
        print("drop list ok:", len(cur))
    elif cmd == "scan-help":
        for n, l in help_hits():
            print(n, l)
        print(len(help_hits()), "hits")
    elif cmd == "scan":
        for k in forbidden_hits():
            print(k[:160])
        print(len(forbidden_hits()), "hits")


if __name__ == "__main__":
    main()
