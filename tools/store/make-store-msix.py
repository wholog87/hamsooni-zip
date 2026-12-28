#!/usr/bin/env python3
"""Microsoft Store용 MSIX 꾸러미 (x64, ARM64). 서명하지 않는다 (스토어가 서명).
쓰는 법: HZ_EDITION=store ./build-windows.sh; HZ_EDITION=store ./build-windows-arm64.sh; python3 tools/store/make-store-msix.py
입력: dist/store/x64/{hamsooni-zip.exe,hz-shellext.dll}, dist/store/arm64/{hamsooni-zip-arm64.exe,hz-shellext.dll} (스토어판 빌드만 받는다)
결과: dist/store/hamsooni-zip-1.0.<빌드>.0-<x64|arm64>.msix + SHA-256 목록
꾸러미를 만들기 전에 exe 와 꾸러미 내용을 검사하고, 포터블 전용 글·파일이 하나라도 있으면 실패한다 (verify_store_exe, verify_payload).
윈도우 11 첫 화면 오른쪽 클릭 메뉴: shellext/ 의 hz-shellext.dll(IExplorerCommand)을 꾸러미 안에 넣고 manifest 가 선언한다
(desktop4/desktop5 fileExplorerContextMenus + com SurrogateServer). 스토어가 서명하므로 exe 는 등록 코드(Add-AppxPackage 등)가 없다.
메뉴 글자는 shellext-<언어>.txt 12개 (lang/ 표에서 만듦) 중 DLL 이 앱 설정 언어(없으면 윈도우 표시 언어)로 고른다.
게시자·꾸러미 이름은 자리표시자다. 스토어에 보이는 게시자 표시 이름은 Wholog로 정했다. Identity Publisher(CN=…)와 매니페스트 PublisherDisplayName은 파트너 센터 계정 생성 후 받은 값으로 반영한다. 지금은 자리표시를 바꾸지 않는다 (HZ_STORE_NAME, HZ_STORE_PUBLISHER)."""
import base64, hashlib, io, os, pathlib, re, subprocess, sys, zipfile, importlib.util

def _stamp_mod():
    path = pathlib.Path(__file__).resolve().parents[1] / "check-exe-stamp.py"
    spec = importlib.util.spec_from_file_location("check_exe_stamp", path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "dist/store"
NAME = os.environ.get("HZ_STORE_NAME", "HamsooniZip")
PUBLISHER = os.environ.get("HZ_STORE_PUBLISHER", "CN=HamsooniZip")
DATE = (2026, 11, 22, 0, 0, 0)

TARGETS = [
    ("x64", ROOT / "dist/store/x64/hamsooni-zip.exe", ROOT / "dist/store/x64"),
    ("arm64", ROOT / "dist/store/arm64/hamsooni-zip-arm64.exe", ROOT / "dist/store/arm64"),
]
ALIAS = "hamsooni-zip.exe"
CLSID = "5B1E7A3C-2D4F-4C8B-9A61-7E3D2F1C0A55"
DLL = "hz-shellext.dll"
# 메뉴 항목 (동작, 한국어 글 = lang/ 표의 키). 순서와 이름은 shellext/src/lib.rs 의 VERBS 와 같아야 한다
MENU_VERBS = [
    ("extract-folder", "폴더 만들어 풀기"), ("extract-here", "여기에 풀기"), ("extract-to", "다른 위치에 풀기…"), ("test", "검사"),
    ("open", "열기"), ("compress", "압축하기…"), ("quickzip", "바로 ZIP 압축"), ("tidy-find", "이 폴더에서 해바라기씨 찾기"),
]
MENU_TITLE = "햄순이zip"
PE_MACHINE = {"x64": 0x8664, "arm64": 0xAA64}
LANGS = ["en", "de", "es", "fr", "id", "ja", "pt", "ru", "vi", "zh-Hans", "zh-Hant"]
# 스토어 exe 에 있으면 안 되는 영문 글 (UTF-8 과 UTF-16 둘 다 찾는다). 포터블 전용 코드의 흔적이다
FORBIDDEN_TOKENS = [
    "Add-AppxPackage", "AllowUnsigned", "hz-shellext", "hamsooni-ctx", "hz_shellext", "SmartScreen",
    "Programs\\HamsooniZip", "Programs/HamsooniZip", "--uninstall-gui", "hamsooni-zip.portable",
    "CurrentVersion\\Run", "RegisteredApplications", "Software\\Classes\\SystemFileAssociations",
    "Software\\Classes\\Directory\\shell", "Software\\Classes\\*\\shell", "fileExplorerContextMenus",
    "HamsooniZip.ContextMenu", "ShellExtensions",
]
# 꾸러미 안에 들어가도 되는 파일 이름 (이 밖의 파일이 있으면 실패)
PAYLOAD_OK = re.compile(r"^(AppxManifest\.xml|resources\.pri|hamsooni-zip\.exe|hz-shellext\.dll|shellext-[A-Za-z-]+\.txt|THIRD-PARTY-NOTICES\.txt|TERMS\.txt|SOURCE-AVAILABILITY\.txt|Assets/[A-Za-z0-9]+(?:\.targetsize-[0-9]+(?:_altform-unplated)?)?\.png|Licenses/[A-Za-z0-9.-]+\.txt)$")

LICENSE_FILES = [
    ("Licenses/LGPL-2.1-7zip-copying.txt", ROOT / "vendor/7zip/DOC/copying.txt"),
    ("Licenses/unRAR-license-7zip.txt", ROOT / "vendor/7zip/DOC/unRarLicense.txt"),
    ("Licenses/unRAR-license.txt", ROOT / "vendor/unrar_sys/vendor/unrar/license.txt"),
]

SOURCE_NOTE = """Hamsooni Zip - source availability (7-Zip / LZMA, GNU LGPL)

This package statically links the 7-Zip 26.06 engine, including its LZMA and LZMA2
code, under the GNU LGPL 2.1 or later (some 7-Zip files are BSD or public domain).
The full GNU LGPL 2.1 text is in Licenses/LGPL-2.1-7zip-copying.txt.

You may modify the 7-Zip/LZMA parts under the LGPL and relink them into the
app. The matching 7-Zip source (7zip-26.06-hamsooni-src.zip) and the relink kit
(relink-kit.zip) for this exact version are published with the program source
on the project's official GitHub Releases page.

This package also includes UnRAR extraction code (unRAR license; see
Licenses/unRAR-license.txt and Licenses/unRAR-license-7zip.txt). The UnRAR
code may not be used to develop a RAR (WinRAR) compatible archiver or to
re-create the RAR compression algorithm.

See THIRD-PARTY-NOTICES.txt for all notices, including 7-Zip/LZMA and UnRAR.

햄순이zip — 소스 제공 (7-Zip / LZMA, GNU LGPL)
이 꾸러미는 7-Zip 26.06 엔진(LZMA·LZMA2 포함)을 GNU LGPL 2.1 이상으로 정적
링크합니다. GNU LGPL 2.1 전문은 Licenses/LGPL-2.1-7zip-copying.txt 에 있습니다.
LGPL에 따라 7-Zip/LZMA 부분을 고친 뒤, 같은 버전의 7-Zip 소스
(7zip-26.06-hamsooni-src.zip)와 다시 링크 키트(relink-kit.zip)로 앱에 다시
링크할 수 있습니다. 해당 파일은 프로그램 소스와 함께 공식 GitHub Releases 에
올라갑니다. 자세한 고지는 THIRD-PARTY-NOTICES.txt 를 보세요.
"""

MANIFEST = """<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
  xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
  xmlns:uap3="http://schemas.microsoft.com/appx/manifest/uap/windows10/3"
  xmlns:desktop="http://schemas.microsoft.com/appx/manifest/desktop/windows10"
  xmlns:desktop4="http://schemas.microsoft.com/appx/manifest/desktop/windows10/4"
  xmlns:desktop5="http://schemas.microsoft.com/appx/manifest/desktop/windows10/5"
  xmlns:com="http://schemas.microsoft.com/appx/manifest/com/windows10"
  xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
  IgnorableNamespaces="uap uap3 desktop desktop4 desktop5 com rescap">
  <Identity Name="{name}" Publisher="{publisher}" Version="{version}" ProcessorArchitecture="{arch}" />
  <Properties>
    <DisplayName>{display}</DisplayName>
    <PublisherDisplayName>Hamsooni Zip</PublisherDisplayName>
    <Logo>Assets/StoreLogo.png</Logo>
  </Properties>
  <Resources>
    <Resource Language="en-us" />
    <Resource Language="ko-kr" />
    <Resource Language="ja-jp" />
    <Resource Language="zh-hans" />
    <Resource Language="zh-hant" />
    <Resource Language="es-es" />
    <Resource Language="de-de" />
    <Resource Language="fr-fr" />
    <Resource Language="ru-ru" />
    <Resource Language="pt-br" />
    <Resource Language="vi-vn" />
    <Resource Language="id-id" />
  </Resources>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.19041.0" MaxVersionTested="10.0.26300.0" />
  </Dependencies>
  <Capabilities>
    <rescap:Capability Name="runFullTrust" />
  </Capabilities>
  <Applications>
    <Application Id="HamsooniZip" Executable="hamsooni-zip.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="{display}" Description="{display}" BackgroundColor="transparent" Square150x150Logo="Assets/Square150x150Logo.png" Square44x44Logo="Assets/Square44x44Logo.png" />
      <Extensions>
        <uap3:Extension Category="windows.appExecutionAlias" Executable="hamsooni-zip.exe" EntryPoint="Windows.FullTrustApplication">
          <uap3:AppExecutionAlias>
            <desktop:ExecutionAlias Alias="{alias}" />
          </uap3:AppExecutionAlias>
        </uap3:Extension>
{fileassocs}
        <desktop4:Extension Category="windows.fileExplorerContextMenus">
          <desktop4:FileExplorerContextMenus>
            <desktop5:ItemType Type="*">
              <desktop5:Verb Id="HamsooniZip" Clsid="{clsid}" />
            </desktop5:ItemType>
            <desktop5:ItemType Type="Directory">
              <desktop5:Verb Id="HamsooniZip" Clsid="{clsid}" />
            </desktop5:ItemType>
            <desktop5:ItemType Type="Directory\\Background">
              <desktop5:Verb Id="HamsooniZip" Clsid="{clsid}" />
            </desktop5:ItemType>
          </desktop4:FileExplorerContextMenus>
        </desktop4:Extension>
        <com:Extension Category="windows.comServer">
          <com:ComServer>
            <com:SurrogateServer DisplayName="Hamsooni Zip context menu">
              <com:Class Id="{clsid}" Path="{dll}" ThreadingModel="STA" />
            </com:SurrogateServer>
          </com:ComServer>
        </com:Extension>
      </Extensions>
    </Application>
  </Applications>
</Package>
"""

CONTENT_TYPES = """<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/vnd.ms-appx.manifest+xml"/><Default Extension="exe" ContentType="application/x-msdownload"/><Default Extension="dll" ContentType="application/x-msdownload"/><Default Extension="png" ContentType="image/png"/><Default Extension="txt" ContentType="text/plain"/><Default Extension="pri" ContentType="application/octet-stream"/><Override PartName="/AppxBlockMap.xml" ContentType="application/vnd.ms-appx.blockmap+xml"/></Types>"""


def blockmap(files):
    out = ['<?xml version="1.0" encoding="UTF-8"?>',
           '<BlockMap xmlns="http://schemas.microsoft.com/appx/2010/blockmap" HashMethod="http://www.w3.org/2001/04/xmlenc#sha256">']
    for name, data in files:
        lfh = 30 + len(name.encode())
        out.append(f'<File Name="{name.replace("/", chr(92))}" Size="{len(data)}" LfhSize="{lfh}">')
        for i in range(0, max(len(data), 1), 65536):
            h = base64.b64encode(hashlib.sha256(data[i:i + 65536]).digest()).decode()
            out.append(f'<Block Hash="{h}"/>')
        out.append('</File>')
    out.append('</BlockMap>')
    return "\n".join(out)


def logos():
    from PIL import Image
    src = Image.open(ROOT / "assets/icons/app256.png").convert("RGBA")
    files = []
    for n, name in ((44, "Square44x44Logo"), (150, "Square150x150Logo"), (50, "StoreLogo")):
        b = io.BytesIO()
        src.resize((n, n), Image.LANCZOS).save(b, "PNG", optimize=True)
        files.append((f"Assets/{name}.png", b.getvalue()))
    return files


def listed_exts():
    src = (ROOT / "src/desktop.rs").read_text(encoding="utf-8")
    block = re.search(r"pub const EXTS: &\[&str\] = &\[(.*?)\];", src, re.S).group(1)
    literals = re.findall(r'"([^"]*)"', block)
    exts = [x for x in literals if re.fullmatch(r"[a-z0-9]+", x)]
    assert exts == literals, f"확장자는 소문자·숫자만 쓸 수 있어요: {[x for x in literals if x not in exts]}"
    assert len(exts) == len(set(exts)), f"확장자가 겹쳐요: {sorted(x for x in set(exts) if exts.count(x) > 1)}"
    assert len(exts) >= 20, exts
    return exts


def file_types():
    return "\n".join(f"              <uap:FileType>.{e}</uap:FileType>" for e in listed_exts())


# 형식 그룹 → 실행 파일에 넣는 씨 아이콘. build.rs 와 src/desktop/portable.rs ICON_GROUPS 와 같아야 한다.
SEED_ICO = [
    ("zip", "fmt-zip.ico"),
    ("7z", "fmt-7z.ico"),
    ("rar", "fmt-rar.ico"),
    ("iso", "fmt-iso.ico"),
    ("tar", "fmt-tar.ico"),
    ("arc", "fmt-arc.ico"),
    ("zipvol", "fmt-split-zip.ico"),
    ("sevenvol", "fmt-split-7z.ico"),
    ("rarvol", "fmt-split-rar.ico"),
    ("vol", "fmt-split-arc.ico"),
    ("gz", "fmt-gz.ico"),
    ("xz", "fmt-xz.ico"),
    ("zst", "fmt-zst.ico"),
]
SEED_SIZES = (16, 24, 32, 48, 64, 128, 256)


def icon_group(ext):
    e = ext.lower()
    src = (ROOT / "src/desktop.rs").read_text(encoding="utf-8")
    fn = re.search(r"pub fn icon_group\(ext: &str\) -> &'static str \{(.*?)^\}", src, re.S | re.M).group(1)
    if len(e) >= 3 and e.startswith("z") and e[1:].isdigit():
        assert "is_zip_span_ext" in fn
        return "zipvol"
    if len(e) >= 3 and e.startswith("r") and e[1:].isdigit():
        return "rarvol"
    if len(e) >= 3 and e.isdigit():
        assert "is_numbered_vol_ext" in fn
        return "vol"
    m = re.search(r"match e \{(.*?)\n\s*_ => \"arc\"", fn, re.S).group(1)
    table = {}
    for arm in m.split(","):
        if "=>" not in arm:
            continue
        left, right = arm.split("=>", 1)
        g = re.search(r'"([a-z0-9]+)"', right).group(1)
        for x in re.findall(r'"([a-z0-9]+)"', left):
            table[x] = g
    return table.get(e, "arc")


def seed_asset(group):
    return "Seed" + group[:1].upper() + group[1:]


def used_seed_groups():
    known = dict(SEED_ICO)
    groups = {}
    for e in listed_exts():
        g = icon_group(e)
        if g not in known:
            raise SystemExit(f"씨 아이콘이 없는 형식 그룹: {g} (.{e})")
        groups.setdefault(g, []).append(e)
    return [(g, groups[g]) for g, _ in SEED_ICO if g in groups]


def seed_logos():
    from PIL import Image
    files = []
    for g, _exts in used_seed_groups():
        path = ROOT / "assets/icons" / dict(SEED_ICO)[g]
        stem = seed_asset(g)
        base = None
        for s in SEED_SIZES:
            with Image.open(path) as im:
                if (s, s) not in im.info["sizes"]:
                    raise SystemExit(f"{path.name} 에 {s}px 씨 그림이 없음")
                im.size = (s, s)
                rgba = im.convert("RGBA")
            if rgba.size != (s, s):
                raise SystemExit(f"{path.name} {s}px 를 읽지 못함")
            b = io.BytesIO()
            rgba.save(b, "PNG", optimize=True)
            data = b.getvalue()
            files.append((f"Assets/{stem}.targetsize-{s}.png", data))
            files.append((f"Assets/{stem}.targetsize-{s}_altform-unplated.png", data))
            if s == 256:
                base = data
        files.append((f"Assets/{stem}.png", base))
    return files


def verify_seed_logos(files):
    """씨 그림: 이름 묶음이 정확하고(크기 빠짐·덤 없음), 각 파일이 크기에 맞는 투명 PNG이며, 그룹끼리 그림이 같지 않음"""
    from PIL import Image
    want = {}
    for g, _exts in used_seed_groups():
        stem = seed_asset(g)
        want[f"Assets/{stem}.png"] = (g, 256)
        for sz in SEED_SIZES:
            want[f"Assets/{stem}.targetsize-{sz}.png"] = (g, sz)
            want[f"Assets/{stem}.targetsize-{sz}_altform-unplated.png"] = (g, sz)
    have = {n for n in files if re.match(r"Assets/Seed", n)}
    if have != set(want):
        raise SystemExit(f"씨 그림 파일이 맞지 않음: 없음 {sorted(set(want) - have)} 덤 {sorted(have - set(want))}")
    for n, (g, sz) in want.items():
        try:
            with Image.open(io.BytesIO(files[n])) as im:
                im.load()
                fmt, mode, size = im.format, im.mode, im.size
                alpha = im.getchannel("A").histogram() if mode == "RGBA" else None
        except Exception as e:
            raise SystemExit(f"{n} 를 PNG 그림으로 읽을 수 없음: {e}")
        if fmt != "PNG" or mode != "RGBA" or size != (sz, sz):
            raise SystemExit(f"{n}: PNG·RGBA·{sz}x{sz} 이어야 하는데 {fmt} {mode} {size}")
        total = sz * sz
        if alpha[0] / total < 0.2 or alpha[255] / total < 0.05:
            raise SystemExit(f"{n}: 투명한 바탕·채워진 씨가 모두 있어야 함 (빈 그림·네모·투명 없는 그림 의심)")
    for n, (g, sz) in want.items():
        if n.endswith("_altform-unplated.png") and files[n] != files[n.replace("_altform-unplated", "")]:
            raise SystemExit(f"{n} 가 plated 짝과 다름")
        if n.endswith(".png") and sz == 256 and ".targetsize" not in n and files[n] != files[n.replace(".png", ".targetsize-256.png")]:
            raise SystemExit(f"{n} 가 256px 그림과 다름")
    for sz in (256, 48, 16):
        seen = {}
        for g, _exts in used_seed_groups():
            d = files[f"Assets/{seed_asset(g)}.targetsize-{sz}.png"]
            if d in seen:
                raise SystemExit(f"두 형식 그룹의 {sz}px 씨 그림이 똑같음: {seen[d]} / {g}")
            seen[d] = g


def file_assocs(display):
    blocks = []
    for g, exts in used_seed_groups():
        fts = "\n".join(f"              <uap:FileType>.{e}</uap:FileType>" for e in exts)
        stem = seed_asset(g)
        blocks.append(
            "        <uap:Extension Category=\"windows.fileTypeAssociation\">\n"
            f"          <uap:FileTypeAssociation Name=\"hamsoonizip.{g}\">\n"
            f"            <uap:DisplayName>{display}</uap:DisplayName>\n"
            f"            <uap:Logo>Assets/{stem}.png</uap:Logo>\n"
            "            <uap:SupportedFileTypes>\n"
            f"{fts}\n"
            "            </uap:SupportedFileTypes>\n"
            "          </uap:FileTypeAssociation>\n"
            "        </uap:Extension>"
        )
    return "\n".join(blocks)


# 언어별 표시 이름: tools/store/make-pri.ps1 로 만든 resources.pri 가 있으면 넣고 ms-resource 로 가리킨다 (없으면 영어 이름 하나)
PRI = pathlib.Path(os.environ["HZ_STORE_PRI"]) if os.environ.get("HZ_STORE_PRI") else None
PRI_NAMES = {"ko-kr": "햄순이zip", "en-us": "Hamsooni Zip"}


def manifest_text(arch, version):
    display = "ms-resource:AppDisplayName" if PRI else "Hamsooni Zip"
    return MANIFEST.format(name=NAME, publisher=PUBLISHER, version=version, arch=arch, alias=ALIAS, fileassocs=file_assocs(display), clsid=CLSID, dll=DLL, display=display)


def verify_pri(manifest, pri):
    """ms-resource 를 쓰면 resources.pri 에 같은 이름 지도·AppDisplayName·한국어/영어 이름이 있어야 함"""
    if "ms-resource:" not in manifest:
        return
    if pri is None or pri[:8] not in (b"mrm_pri2", b"mrm_pri3"):
        raise SystemExit("manifest 가 ms-resource 를 쓰는데 resources.pri 가 없거나 PRI 파일이 아님")
    wide = lambda t: t.encode("utf-16-le")
    miss = [t for t in [NAME, "AppDisplayName", *PRI_NAMES.values()] if wide(t) not in pri and t.encode() not in pri]
    if miss:
        raise SystemExit(f"resources.pri 에 빠진 것: {miss} (make-pri.ps1 -Name {NAME} 로 다시 만들기)")


def lib_verbs():
    src = (ROOT / "shellext/src/lib.rs").read_text(encoding="utf-8")
    block = re.search(r"const VERBS: &\[\(&str(?:, bool)+\)\] = &\[(.*?)\];", src, re.S).group(1)
    return re.findall(r'\("([a-z-]+)"', block)


def lib_clsid():
    src = (ROOT / "shellext/src/lib.rs").read_text(encoding="utf-8")
    h = re.search(r"GUID::from_u128\(0x([0-9a-f_]{36})\)", src).group(1).replace("_", "").upper()
    return f"{h[:8]}-{h[8:12]}-{h[12:16]}-{h[16:20]}-{h[20:]}"


def ctx_exts():
    """탐색기 메뉴를 붙일 압축 확장자: 파일 연결 목록 + 분할 첫 조각 (src/desktop/portable.rs 의 ctx_exts 와 같아야 한다)"""
    src = (ROOT / "src/desktop/portable.rs").read_text(encoding="utf-8")
    extra = re.search(r"pub fn ctx_exts\(\).*?v\.extend\(\[(.*?)\]\)", src, re.S).group(1)
    base = re.findall(r"<uap:FileType>\.([a-z0-9]+)</uap:FileType>", file_types())
    return base + re.findall(r'"([a-z0-9]+)"', extra)


def menu_files():
    """언어별 메뉴 글자 파일 shellext-<언어>.txt: lang/ 표에서 만든다 (한국어는 키 그대로). 번역이 비면 실패"""
    lang = ROOT / "lang"
    keys = (lang / "_keys.txt").read_text(encoding="utf-8").splitlines()
    pos = {k: i for i, k in enumerate(keys)}
    exts = ",".join(ctx_exts())
    out = []
    for code in ["ko"] + LANGS:
        table = None if code == "ko" else (lang / f"{code}.txt").read_text(encoding="utf-8").splitlines()

        def tr(k):
            if table is None:
                return k
            if k not in pos or table[pos[k]] in ("", "-"):
                raise SystemExit(f"메뉴 글자 번역이 없어요 ({code}): {k}")
            return table[pos[k]]

        lines = [f"title={tr(MENU_TITLE)}"] + [f"v.{v}={tr(k)}" for v, k in MENU_VERBS] + [f"exts={exts}"]
        out.append((f"shellext-{code}.txt", ("\n".join(lines) + "\n").encode()))
    return out


def drop_strings():
    """스토어 exe 에 없어야 하는 글: lang/_store_drop.txt 의 원문과 11개 언어 번역, 도움말의 포터블 줄.
    각각 (글, 다른 남는 글의 일부인가). 남는 글과 줄 전체가 같으면 가릴 수 없어 뺀다"""
    lang = ROOT / "lang"
    keys = (lang / "_keys.txt").read_text(encoding="utf-8").splitlines()
    drop = (lang / "_store_drop.txt").read_text(encoding="utf-8").splitlines()
    pos = {k: i for i, k in enumerate(keys)}
    tables = {c: (lang / f"{c}.txt").read_text(encoding="utf-8").splitlines() for c in LANGS}
    gone = [pos[k] for k in drop]
    kept = sorted(set(range(len(keys))) - set(gone))
    kept_lines = {keys[i] for i in kept} | {t[i] for t in tables.values() for i in kept}
    help_kept = []
    help_portable = []
    for f in sorted((ROOT / "help").glob("*.txt")):
        for line in f.read_text(encoding="utf-8").splitlines():
            if line.startswith("%portable "):
                help_portable.append(line[len("%portable "):])
            elif line.startswith("%store "):
                help_kept.append(line[len("%store "):])
            else:
                help_kept.append(line)
    kept_blob = "\n".join(kept_lines | set(help_kept))
    out = []
    for i in gone:
        for text in [keys[i]] + [t[i] for t in tables.values()]:
            if text and text != "-" and text not in kept_lines:
                out.append((text, text in kept_blob or len(text) < 10))
    for rest in help_portable:
        if len(rest) > 24 and rest not in kept_blob:
            out.append((rest, False))
    return out


def ignore_polluted_env():
    """밖의 CARGO_TARGET_DIR·HZ_EDITION 은 쓰지 않는다. 입력은 항상 dist/store/ 의 스토어판 exe 다."""
    os.environ.pop("CARGO_TARGET_DIR", None)
    os.environ.pop("HZ_EDITION", None)


def verify_store_exe(exe, build=None, commit=None):
    """스토어판 exe 인지, 포터블 전용 글·코드 흔적이 없는지. 하나라도 있으면 실패 (SystemExit)"""
    data = exe.read_bytes()
    bad = []
    if b"edition:store" not in data or b"edition:portable" in data:
        bad.append("판 표시가 스토어판이 아님 (HZ_EDITION=store 로 빌드한 exe 만 쓸 수 있음)")
    # 꾸러미 버전 1.0.<HZ_BUILD>.0 과 exe 도장이 같아야 한다
    if build is not None:
        stamp_commit = commit if commit is not None else os.environ.get("HZ_COMMIT", "").strip() or None
        bad.extend(_stamp_mod().stamp_problems(data, "store", str(build), stamp_commit))
    for tok in FORBIDDEN_TOKENS:
        for enc in ("utf-8", "utf-16-le"):
            if tok.encode(enc) in data:
                bad.append(f"금지 글 ({enc}): {tok}")
    for text, shared in drop_strings():
        raw = text.encode("utf-8")
        if shared:
            if b"\n" + raw + b"\n" in data:
                bad.append(f"포터블 전용 줄이 언어 표에 남음: {text[:50]}")
        elif raw in data:
            bad.append(f"포터블 전용 글: {text[:50]}")
    if bad:
        print(f"스토어 꾸러미를 만들 수 없어요: {exe}", file=sys.stderr)
        for b in bad[:40]:
            print("  -", b, file=sys.stderr)
        if len(bad) > 40:
            print(f"  … 외 {len(bad) - 40}건", file=sys.stderr)
        raise SystemExit(1)


def verify_payload(payload, arch=None):
    """꾸러미에 허용된 파일만 있고, manifest 에 실행 별칭·파일 연결·첫 화면 오른쪽 클릭 메뉴(com 서버)가 있고,
    서명 없는 설치 흔적이 없고, DLL·12개 언어 메뉴 글자가 맞는지"""
    names = [n for n, _ in payload]
    low = [n.lower() for n in names]
    if len(low) != len(set(low)):
        raise SystemExit(f"꾸러미에 같은 이름(대소문자 무시)이 두 번 있음: {sorted(set(n for n in low if low.count(n) > 1))}")
    files = dict(payload)
    stray = [n for n in files if not PAYLOAD_OK.match(n)]
    if stray:
        raise SystemExit(f"꾸러미에 허용되지 않은 파일: {stray}")
    manifest = files["AppxManifest.xml"].decode()
    verify_pri(manifest, files.get("resources.pri"))
    logos_xml = re.findall(r"<uap:Logo>(Assets/[^<]+)</uap:Logo>", manifest)
    if not logos_xml:
        raise SystemExit("형식 연결에 씨 그림(uap:Logo)이 없음")
    miss_logo = [n for n in logos_xml if n not in files]
    if miss_logo:
        raise SystemExit(f"manifest 의 씨 그림이 꾸러미에 없음: {miss_logo}")
    verify_seed_logos(files)
    names = re.findall(r'<uap:FileTypeAssociation Name="([^"]+)">', manifest)
    if len(names) != len(set(names)) or any(not n.startswith("hamsoonizip.") for n in names):
        raise SystemExit(f"형식 연결 이름이 겹치거나 비었음: {names}")
    if 'Name="hamsoonizip">' in manifest:
        raise SystemExit("형식을 하나의 연결로 묶으면 안 됨")
    got = re.findall(r"<uap:FileType>\.([a-z0-9]+)</uap:FileType>", manifest)
    if sorted(got) != sorted(listed_exts()) or len(got) != len(set(got)):
        raise SystemExit(f"형식 목록이 앱 목록과 다름: {got}")
    need = ["windows.appExecutionAlias", f'Alias="{ALIAS}"', "windows.fileTypeAssociation",
            "windows.fileExplorerContextMenus", "windows.comServer", "<com:SurrogateServer", f'Path="{DLL}"',
            'desktop5:ItemType Type="*"', 'desktop5:ItemType Type="Directory"', 'desktop5:ItemType Type="Directory\\Background"', 'ThreadingModel="STA"']
    miss = [x for x in need if x not in manifest]
    if manifest.count(f'Clsid="{CLSID}"') != 3 or manifest.count(f'Class Id="{CLSID}"') != 1:
        miss.append("CLSID 가 메뉴 두 곳과 com 클래스에 같게 들어 있어야 함")
    banned = [x for x in ("AllowUnsigned", "AllowExternalContent", "unvirtualizedResources", "uap10:", "Add-AppxPackage", "windows.appExtension") if x in manifest]
    if miss or banned:
        raise SystemExit(f"manifest 확인 실패: 없음 {miss} 있으면 안 됨 {banned}")
    if lib_clsid() != CLSID or lib_verbs() != [v for v, _ in MENU_VERBS]:
        raise SystemExit("DLL 소스의 CLSID·메뉴 항목이 이 스크립트와 다름 (shellext/src/lib.rs)")
    dll = files.get(DLL)
    if dll is None or dll[:2] != b"MZ":
        raise SystemExit(f"꾸러미에 {DLL} 이 없거나 실행 파일이 아님")
    if arch:
        off = int.from_bytes(dll[0x3C:0x40], "little")
        machine = int.from_bytes(dll[off + 4:off + 6], "little")
        if dll[off:off + 4] != b"PE\0\0" or machine != PE_MACHINE[arch]:
            raise SystemExit(f"{DLL} 의 CPU 종류가 {arch} 가 아님")
    for code in ["ko"] + LANGS:
        name = f"shellext-{code}.txt"
        if name not in files:
            raise SystemExit(f"메뉴 글자 파일이 없어요: {name}")
        rows = dict(l.split("=", 1) for l in files[name].decode().splitlines() if "=" in l)
        want = ["title", "exts"] + [f"v.{v}" for v, _ in MENU_VERBS]
        bad = [k for k in want if not rows.get(k)]
        if bad:
            raise SystemExit(f"{name} 에 빠진 줄: {bad}")


def build_number():
    r = subprocess.run(["git", "rev-list", "--count", "HEAD"], cwd=ROOT, capture_output=True, text=True)
    return int(os.environ.get("HZ_BUILD") or r.stdout.strip() or 0)


def package(arch, exe, notices_dir, build):
    verify_store_exe(exe, build=build)
    version = f"1.0.{build}.0"
    payload = [("AppxManifest.xml", manifest_text(arch, version).encode())]
    payload.append(("hamsooni-zip.exe", exe.read_bytes()))
    payload.append((DLL, (notices_dir / DLL).read_bytes()))
    payload += menu_files()
    payload += logos()
    payload += seed_logos()
    if PRI:
        payload.append(("resources.pri", PRI.read_bytes()))
    payload.append(("THIRD-PARTY-NOTICES.txt", (notices_dir / "THIRD-PARTY-NOTICES.txt").read_bytes()))
    payload.append(("TERMS.txt", (notices_dir / "TERMS.txt").read_bytes()))
    payload.append(("SOURCE-AVAILABILITY.txt", SOURCE_NOTE.encode()))
    for arc, path in LICENSE_FILES:
        payload.append((arc, path.read_bytes()))
    verify_payload(payload, arch)
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_STORED) as z:
        extra = [("AppxBlockMap.xml", blockmap(payload).encode()), ("[Content_Types].xml", CONTENT_TYPES.encode())]
        for name, data in payload + extra:
            zi = zipfile.ZipInfo(name, DATE)
            zi.compress_type = zipfile.ZIP_STORED
            zi.create_system = 0
            z.writestr(zi, data)
    path = OUT / f"hamsooni-zip-{version}-{arch}.msix"
    path.write_bytes(buf.getvalue())
    return path, version


if __name__ == "__main__":
    ignore_polluted_env()
    if "--check-exe" in sys.argv:
        build = os.environ.get("HZ_BUILD", "").strip() or None
        commit = os.environ.get("HZ_COMMIT", "").strip() or None
        for a in sys.argv[sys.argv.index("--check-exe") + 1:]:
            verify_store_exe(pathlib.Path(a), build=build)
            print("스토어판 exe 확인 통과:", a)
        raise SystemExit(0)
    OUT.mkdir(parents=True, exist_ok=True)
    build = build_number()
    lines = []
    for arch, exe, nd in TARGETS:
        p, v = package(arch, exe, nd, build)
        lines.append(f"{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.name}  ({p.stat().st_size} bytes)")
        lines.append(f"{hashlib.sha256(exe.read_bytes()).hexdigest()}  {exe.name}  ({exe.stat().st_size} bytes)")
    (OUT / "SHA256.txt").write_text("\n".join(lines) + "\n")
    print("\n".join(lines))
