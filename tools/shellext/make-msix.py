#!/usr/bin/env python3
"""윈도우 11 새 오른쪽 클릭 메뉴용 '외부 위치(sparse)' 꾸러미 만들기 (z).

- 꾸러미에는 AppxManifest.xml 만 들어간다 (실행 파일·DLL·그림은 모두 설치 폴더 = 외부 위치).
- 서명 없음: 게시자 이름에 마이크로소프트가 정한 '서명 없음' OID 를 넣어 `Add-AppxPackage -AllowUnsigned` 로 등록.
  실행 파일이 꾸러미 안에 없어서 관리자 권한 없이 사용자 한 명에게만 등록된다.
- 결과는 매번 같은 바이트 (시각 고정) → assets/shellext/hamsooni-ctx.msix 로 저장하고 exe 에 넣는다.
- 로고 PNG(44·150)도 여기서 app256.png 로부터 만든다 (설치 폴더에 같이 씀).
쓰는 법: python3 tools/shellext/make-msix.py
"""
import base64, hashlib, io, pathlib, zipfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "assets/shellext"
CLSID = "5B1E7A3C-2D4F-4C8B-9A61-7E3D2F1C0A55"  # shellext/src/lib.rs CLSID 와 같아야 함
VERSION = "1.0.0.0"

MANIFEST = f"""<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
  xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
  xmlns:uap10="http://schemas.microsoft.com/appx/manifest/uap/windows10/10"
  xmlns:desktop4="http://schemas.microsoft.com/appx/manifest/desktop/windows10/4"
  xmlns:desktop5="http://schemas.microsoft.com/appx/manifest/desktop/windows10/5"
  xmlns:com="http://schemas.microsoft.com/appx/manifest/com/windows10"
  xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
  IgnorableNamespaces="uap uap10 desktop4 desktop5 com rescap">
  <Identity Name="HamsooniZip.ContextMenu" Publisher="CN=HamsooniZip, OID.2.25.311729368913984317654407730594956997722=1" Version="{VERSION}" ProcessorArchitecture="neutral" />
  <Properties>
    <DisplayName>Hamsooni Zip context menu</DisplayName>
    <PublisherDisplayName>Hamsooni Zip</PublisherDisplayName>
    <Logo>hz-logo-150.png</Logo>
    <uap10:AllowExternalContent>true</uap10:AllowExternalContent>
  </Properties>
  <Resources>
    <Resource Language="en-us" />
  </Resources>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.22000.0" MaxVersionTested="10.0.26300.0" />
  </Dependencies>
  <Capabilities>
    <rescap:Capability Name="runFullTrust" />
    <rescap:Capability Name="unvirtualizedResources" />
  </Capabilities>
  <Applications>
    <Application Id="HamsooniZip" Executable="hamsooni-zip.exe" uap10:TrustLevel="mediumIL" uap10:RuntimeBehavior="win32App">
      <uap:VisualElements AppListEntry="none" DisplayName="Hamsooni Zip" Description="Hamsooni Zip context menu" BackgroundColor="transparent" Square150x150Logo="hz-logo-150.png" Square44x44Logo="hz-logo-44.png" />
      <Extensions>
        <desktop4:Extension Category="windows.fileExplorerContextMenus">
          <desktop4:FileExplorerContextMenus>
            <desktop5:ItemType Type="*">
              <desktop5:Verb Id="HamsooniZip" Clsid="{CLSID}" />
            </desktop5:ItemType>
            <desktop5:ItemType Type="Directory">
              <desktop5:Verb Id="HamsooniZip" Clsid="{CLSID}" />
            </desktop5:ItemType>
          </desktop4:FileExplorerContextMenus>
        </desktop4:Extension>
        <com:Extension Category="windows.comServer">
          <com:ComServer>
            <com:SurrogateServer DisplayName="Hamsooni Zip context menu">
              <com:Class Id="{CLSID}" Path="hz-shellext.dll" ThreadingModel="STA" />
            </com:SurrogateServer>
          </com:ComServer>
        </com:Extension>
      </Extensions>
    </Application>
  </Applications>
</Package>
"""

CONTENT_TYPES = """<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/vnd.ms-appx.manifest+xml"/><Override PartName="/AppxBlockMap.xml" ContentType="application/vnd.ms-appx.blockmap+xml"/></Types>"""

DATE = (2026, 11, 16, 0, 0, 0)


def blockmap(files):
    out = ['<?xml version="1.0" encoding="UTF-8"?>',
           '<BlockMap xmlns="http://schemas.microsoft.com/appx/2010/blockmap" HashMethod="http://www.w3.org/2001/04/xmlenc#sha256">']
    for name, data in files:
        lfh = 30 + len(name.encode())
        out.append(f'<File Name="{name}" Size="{len(data)}" LfhSize="{lfh}">')
        for i in range(0, max(len(data), 1), 65536):
            h = base64.b64encode(hashlib.sha256(data[i:i + 65536]).digest()).decode()
            out.append(f'<Block Hash="{h}"/>')
        out.append('</File>')
    out.append('</BlockMap>')
    return "\n".join(out)


def build():
    man = MANIFEST.encode("utf-8")
    payload = [("AppxManifest.xml", man)]
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_STORED) as z:
        for name, data in payload + [("AppxBlockMap.xml", blockmap(payload).encode()), ("[Content_Types].xml", CONTENT_TYPES.encode())]:
            zi = zipfile.ZipInfo(name, DATE)
            zi.compress_type = zipfile.ZIP_STORED
            zi.create_system = 0
            z.writestr(zi, data)
    return buf.getvalue()


def logos():
    from PIL import Image
    src = Image.open(ROOT / "assets/icons/app256.png").convert("RGBA")
    for n in (44, 150):
        b = io.BytesIO()
        src.resize((n, n), Image.LANCZOS).save(b, "PNG", optimize=True)
        (OUT / f"hz-logo-{n}.png").write_bytes(b.getvalue())


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / "hamsooni-ctx.msix").write_bytes(build())
    # 개발자 모드용: 같은 매니페스트를 풀어 둔 채 등록 (`Add-AppxPackage -Register`). 서명 없음 OID 는 빼야 함 (0x80073D2D)
    (OUT / "AppxManifest-dev.xml").write_bytes(MANIFEST.replace(", OID.2.25.311729368913984317654407730594956997722=1", "").encode("utf-8"))
    logos()
    for f in sorted(OUT.iterdir()):
        print(f.name, f.stat().st_size, hashlib.sha256(f.read_bytes()).hexdigest()[:16])
