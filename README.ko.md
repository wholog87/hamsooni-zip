# 햄순이zip 🐹

[웹사이트](https://wholog87.github.io/hamsooni-zip/ko/) · [Microsoft Store](https://apps.microsoft.com/detail/9N8W5XM9VLV2)

햄순이zip은 ZIP과 7Z 압축 파일을 만들고 ZIP, 7Z, RAR, TAR 등의 압축 파일을 푸는 윈도우용 프로그램입니다.

exe 파일 하나로 실행되며, 광고와 상주 프로그램이 없고 외부 인터넷에 연결하지 않습니다.

## 다운로드

| 버전 | 내려받기 |
|---|---|
| v1.0.1 (최신) | [hamsooni-zip.exe](https://github.com/wholog87/hamsooni-zip/releases/download/v1.0.1/hamsooni-zip.exe) · [릴리스 페이지](https://github.com/wholog87/hamsooni-zip/releases/tag/v1.0.1) · [전체 릴리스](https://github.com/wholog87/hamsooni-zip/releases) |


(English: [README.md](README.md))

버전 **1.0.1** · 윈도우 10/11 64비트 · Rust + egui · 자체 코드 MIT ([라이선스](#라이선스))

## 핵심 기능

- **목차 ZIP(`--ai-zip`):** 맨 앞에 목차 파일(`AI_INDEX.json`)이 들어간 ZIP입니다. 압축을 풀지 않고 파일 이름·종류·메모를 찾아볼 수 있습니다. 압축 설정의 「방식」에서 「목차 ZIP」을 고르거나 명령줄에서 `--ai-zip`을 씁니다. 이미 있는 ZIP·7Z·RAR은 도구의 「목차 넣기…」로 목차가 든 새 ZIP을 옆에 만듭니다(원본은 그대로 둡니다). 「압축 속 파일 찾기」는 이 목차를 바로 읽습니다.

  **알려진 문제 (2026-12-30):** 일부 목차 ZIP이 7-Zip 등 다른 프로그램에서 열리지 않는 버그가 발견되어 수정 중입니다. 1.0.1에서 파일이 300개, 500개, 1,000개인 목차 ZIP에 이 버그가 발생했으며, 발생 여부는 파일 수와 파일 이름에 따라 다릅니다. 햄순이zip에서는 풀립니다. 1.1에서 수정할 예정이며, 그 전까지 다른 사람에게 보낼 파일은 일반 ZIP으로 만들어 주십시오.

  목차를 넣지 않은 일반 압축은 이 버그와 관계없이 정상적으로 열립니다.

- **압축영수증(`--receipt`):** 압축 파일 옆에 만든 때, 크기, SHA-256 등을 적은 `이름.압축영수증.txt`(영어 화면에서는 `.receipt.txt`)를 만듭니다(기본 꺼짐). 영수증을 창에 끌어다 놓으면 옆의 압축 파일과 비교합니다. 명령줄에서는 `--receipt`로 만들고 `receipt`로 맞춰 봅니다.
- **미리 보기:** Space 키로 압축 파일 안의 그림·글·문서 내용을 풀지 않고 봅니다.
- **명령줄:** 목록·풀기·만들기·검사 등을 명령줄에서도 할 수 있습니다([명령줄](#명령줄)).

## 할 수 있는 일

- **풀기·열기:** ZIP, 7Z, RAR(RAR4·RAR5, 암호, 여러 조각), TAR, GZ, TGZ, BZ2, XZ, ZST, LZ, LZMA, LZ4, Z, ISO, UDF, IMG, CAB, WIM, LZH, ARJ, CPIO, RPM, DEB, XAR, DMG, VHD, MSI, CHM 등. 나뉜 파일은 아무 조각이나 열면 됩니다(`.001`, `.z01`, `.part1.rar`, `.r00` …).
- **만들기:** ZIP(기본 Deflate, 고르면 Zstd·저장만), 7Z(LZMA2, AES-256·이름 숨기기), TAR·TAR.GZ·TAR.XZ·TAR.ZST, 나누기. 자동 풀기 exe는 명령줄과 상세 모드용입니다. 지메일 등 여러 메일은 exe와 exe가 든 압축 파일을 막습니다.
- **암호:** ZIP·7Z 모두 AES-256. 윈도우 탐색기에서도 열려야 하는 ZIP은 옛 방식 암호(ZipCrypto)를 고를 수 있습니다(약하다고 알려 주며, 기본은 꺼짐). 암호는 저장하거나 기록하지 않습니다.
- **자동 폴더 풀기:** 맨 위에 하나뿐이면 그대로, 여러 개면 새 폴더에 풉니다. 있는 파일은 기본으로 덮어쓰지 않고 「이름 (2)」로 풉니다. 「합쳐 풀기」는 겹칠 때마다 묻고, 덮어쓴 원래 파일은 휴지통으로 보냅니다.
- **안전:** 폴더 밖으로 쓰기(`../`, 드라이브 경로, 예약 이름) 막기, 링크 따라가지 않기, 남은 공간·실제 쓴 양 검사(압축 폭탄 방어), 「인터넷에서 받은 파일」 표시 유지, 맥 이름 정리, 대소문자 겹침 처리, 임시 폴더에 먼저 풀고 옮기기, 미리 보기로 고친 파일 지키기.
- **한글·옛 이름:** 옛 ZIP의 CP949(그리고 일본어·중국어·서유럽어) 이름, 만들 때 「한글 이름 호환(CP949)」 선택.
- **12개 언어** 화면, 화면 읽기 프로그램 지원.
- **정리 찾기 방식:** 상세 모드에서는 압축 파일 정리의 찾기 방식(폴더 깊이, 찾을 압축 파일 최대 개수, 네트워크 읽기 속도, 파일 하나 검사 제한 시간)을 바꿀 수 있습니다. 쉬운 모드와 일반 모드에서는 기본값으로 찾습니다.
- **짧은 화면:** 창이 짧거나 글자가 커져도 정리 표, 아래 단추, 설정 목록은 화면 안에 남습니다.
- **설치는 선택:** 기본은 무설치입니다. 설치해도 `%LOCALAPPDATA%` 안에만 설치합니다(관리자 권한 없음). 파일 연결은 기본 꺼짐이고, 윈도우가 맡던 형식은 빼앗지 않습니다. 「완전 제거」는 햄순이zip이 만든 것만 지웁니다. 업데이트해도 파일 연결은 그대로입니다.
- **임시 파일 정리:** 작업이 끝나거나 취소되면 바로 지우고, 갑자기 꺼졌으면 다음 실행 때 정리합니다. 설정 폴더·파일 연결·오른쪽 클릭 메뉴는 「완전 제거」로 지웁니다.
- **도구:** 압축 파일 검사(여러 개 한꺼번에), 압축 뒤 검사와 SHA-256, ZIP 고치기, 두 압축 파일 비교, 미리 보기(Space), 압축 전 결과 크기 미리 보기, 압축영수증(선택), 정보 지우기(보조 파일·사진 위치), 「보내기 좋게」 나누기, 「압축 파일 정리」(다운로드 등에서 오래된·겹친 압축 파일을 찾아, 고른 것만 휴지통으로), 예약 압축.
- **악성코드 검사(선택, 윈도우 AMSI):** 압축 파일 속 파일을 PC에 설치된 백신(예: Microsoft Defender)에 메모리에서 보여 줍니다. 디스크에 풀지 않고, 햄순이zip은 인터넷을 쓰지 않습니다.

## 광고와 인터넷 연결

- 광고가 없습니다.
- 프로그램이 외부 인터넷에 연결하지 않습니다. 업데이트를 확인하려고 접속하지도 않습니다.
- 예외는 하나입니다. 무설치 exe를 만든 날부터 6개월쯤 지나면 「새 집」 안내가 뜨는데, 이때 이용자가 「가볼래요」를 직접 누르면 기본 브라우저가 GitHub 릴리스 페이지를 엽니다. 프로그램이 직접 접속하지는 않습니다.

## 받기

공식 [GitHub Releases](https://github.com/wholog87/hamsooni-zip/releases) 페이지에서 받을 수 있습니다.

| 받는 곳 | 받는 것 | 서명 |
|---|---|---|
| **GitHub Releases** | 소스 코드 + `hamsooni-zip.exe`(무설치로 쓰거나 직접 설치 가능) + `SHA256SUMS.txt`, LGPL을 위한 `relink-kit.zip`·`7zip-26.06-hamsooni-src.zip` | **코드 서명 없음** (아래 「Windows의 PC 보호」 참고) |

GitHub의 무설치 `hamsooni-zip.exe`는 코드 서명이 없습니다. 실행 전에 `SHA256SUMS.txt`로 해시를 확인하십시오. 서명 없는 exe는 백신이 잘못 잡을 수도 있습니다.

### SHA-256 확인하기 (GitHub에서 받았을 때)

배포 페이지의 `SHA256SUMS.txt` 값과 같은지 비교하십시오.

```bat
certutil -hashfile hamsooni-zip.exe SHA256
```

PowerShell이라면 `Get-FileHash .\hamsooni-zip.exe -Algorithm SHA256`. 값이 다르면 실행하지 마십시오.

### 「Windows의 PC 보호」 창이 뜰 때

GitHub의 exe는 코드 서명이 없어서 처음 실행할 때 **Windows의 PC 보호**(SmartScreen) 창이 뜰 수 있습니다. 먼저 SHA-256을 확인한 뒤 **추가 정보** → **실행**을 누르십시오.

## 업데이트와 보안

- **GitHub 무설치판**은 스스로 업데이트하지 않습니다. 가끔 배포 페이지를 확인하십시오. 이 exe를 만든 날부터 6개월쯤 지나면 「새 집」 안내가 뜹니다(가볼래요 / 다음에 / 6개월 동안 묻지 않기). 「가볼래요」를 누르면 기본 브라우저가 배포 페이지를 열 뿐이며, 프로그램이 직접 접속하지는 않습니다.
- 한계: 6개월 안에 나온 급한 보안 수정은 「새 집」 안내로 알릴 수 없습니다. 그런 수정은 GitHub 공지로 알립니다.
- 공식 배포처는 GitHub입니다. 그 밖의 사이트에 올라온 파일은 받지도 실행하지도 마십시오.

## 무설치 프로그램의 한계와 불편한 점

- 화면을 직접 그리는 방식으로 만들어서, 창 크기나 화면 배율, 언어에 따라 일부 글자가 잘리거나 밀리는 등의 표시 오류가 있을 수 있습니다.
- **exe에 코드 서명이 없습니다**(위 안내). 서명 없는 새 exe라 백신이 잘못 잡을 수도 있습니다.
- 윈도우 64비트용입니다(ARM64 빌드도 있지만 실제 ARM PC에서는 시험하지 못했습니다). RAR는 풀기만 합니다(UnRAR 라이선스).
- 윈도우 11 새 오른쪽 클릭 메뉴는 서명된 꾸러미가 있어야 켜집니다. 그 밖에는 옛 메뉴(「추가 옵션 표시」)에 있습니다. 새 버전 확인 기능은 없습니다(인터넷에 연결하지 않는 설계).
- 악성코드 검사: AMSI는 위협 이름을 알려 주지 않고(어느 백신이 검사했는지만 알려 줌), 실시간 보호가 꺼져 있으면 찾지 못할 수 있으며, 압축 파일 안의 압축 파일은 열어 보지 않습니다. 백신을 대신하지는 않습니다.
- ZIP 고치기는 읽을 수 있는 것만 살립니다. 망가진 내용을 되살리지는 못합니다.
- 한국어 외 번역은 번역기를 썼습니다. 어색한 곳을 알려 주시면 고치겠습니다.
- PKWARE 강력 암호 중 3DES·RC2·인증서 방식은 풀지 못합니다(비밀번호 + AES는 풉니다).

## 문의

일반 문의와 버그는 GitHub 이슈, 또는 이메일 `wholog.kr@gmail.com`으로 보내 주십시오.

버그를 알릴 때는 도움말(H) → ℹ 정보 → 「진단 정보 저장」으로 진단 정보 파일을 만든 뒤, 미리 보기에서 민감한 파일 이름이나 경로가 없는지 확인하고 첨부해 주십시오.

개인정보처리방침은 저장소의 `PRIVACY.md`에 있습니다. 다른 언어는 `docs/privacy/`에 있습니다.

## 빌드

리눅스에서 윈도우 exe를 크로스 빌드합니다.

```sh
rustup target add x86_64-pc-windows-gnu
# llvm-mingw(UCRT) 20261020을 ~/tools에 풀기 (또는 LLVM_MINGW=경로)
./build-windows.sh          # -> dist/portable/x64/hamsooni-zip.exe (+ 다시 링크 키트, 고지).
sha256sum dist/portable/x64/hamsooni-zip.exe
cargo test                  # 핵심 시험은 리눅스에서
```

빌드 스크립트는 llvm-mingw 20261020을 기본으로 씁니다.

## 명령줄


```
hamsooni-zip l <압축파일>                  목록
hamsooni-zip x <압축파일> <대상폴더>       풀기
hamsooni-zip a <결과> <입력…>              만들기
  [--password P] [--format zip|7z|tar|…] [--method deflate|zstd|store] [--zipcrypto]
  [--threads N] [--verify] [--receipt[=summary|list|hashes]] [--split email|fat32|10M] …
  [--ai-zip]                               목차 ZIP
hamsooni-zip t <압축파일…>                 검사
hamsooni-zip repair <zip>                  ZIP 고쳐서 새 파일로
hamsooni-zip scan <압축파일> [항목…]       AMSI 악성코드 검사 (종료 코드 10 = 찾음, 11 = AMSI 없음)
hamsooni-zip receipt <파일.receipt.txt>    영수증과 압축 파일 맞춰 보기
```

명령줄의 `--password`는 같은 PC의 다른 프로그램(작업 관리자 등)에서 보일 수 있습니다. 시험·자동화에만 쓰십시오.

## 라이선스

- 햄순이zip 자체 코드: **MIT** — [LICENSE](LICENSE) (Copyright (c) 2026 Wholog).
- **이름과 표시:** 「Hamsooni Zip」과 「햄순이zip」이라는 이름, 그리고 로고·아이콘·햄스터 캐릭터·햄스터 사진(`assets/easter/hamsooni.webp` 등)은 MIT 라이선스로 허락하지 않습니다. 포크하거나 고친 버전은 다른 이름과 로고를 써야 하고, 사진을 쓰면 안 되며, 공식 제품인 것처럼 알려서는 안 됩니다. 받을 수 있는 곳은 공식 GitHub뿐입니다.
- 함께 들어 있는 제3자 코드는 각자의 라이선스를 따릅니다. 전문은 [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt)에 있습니다.
  - **7-Zip 26.06**(정적 링크): GNU LGPL 2.1 이상(일부 BSD·public domain). 고친 7-Zip으로 다시 링크할 수 있게 다시 링크 키트와 7-Zip 소스를 함께 배포합니다. RAR 풀기 파일에는 unRAR 제한이 더해집니다.
  - **UnRAR 7.23**(`unrar_sys`, 2026-06-27 공식 안정판 소스): UnRAR 라이선스. 공식 제한(2항) 전문은 다음과 같습니다.

    UnRAR source code may be used in any software to handle
    RAR archives without limitations free of charge, but cannot be
    used to develop RAR (WinRAR) compatible archiver and to
    re-create RAR compression algorithm, which is proprietary.
    Distribution of modified UnRAR source code in separate form
    or as a part of other software is permitted, provided that
    full text of this paragraph, starting from "UnRAR source code"
    words, is included in license, or in documentation if license
    is not available, and in source code comments of resulting package.

    7-Zip 쪽에 들어 있는 제한 문장도 함께 둡니다. 전문은 [LICENSE](LICENSE)와 [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt)에 있습니다.
  - **Rust 크레이트**: 각자 라이선스(대부분 MIT / Apache-2.0), 전문 포함.
- **HWP 미리 보기 출처:** 본 제품은 한컴의 HWP 문서 파일(.hwp) 공개 문서를 참고하여 개발하였습니다. 한컴 프로그램·뷰어·글꼴을 묶거나 재배포하지 않습니다. 미리 보기는 공개 규격으로 글만 보여 줍니다.
- [TERMS.txt](TERMS.txt)는 프로그램 안에서 보여 주는 짧은 이용 조건입니다.
- **아이콘**: 압축 형식 아이콘(`assets/icons/fmt-*`)은 우리 스크립트 [`tools/icons/gen_seed_icons.py`](tools/icons/gen_seed_icons.py)로 처음부터 그린 것이라 나머지 코드처럼 MIT입니다. 아이콘 위 글자는 Nunito 글꼴(SIL OFL 1.1)로 그렸고, 글꼴 파일 자체는 함께 배포하지 않습니다.
