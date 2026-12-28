# 형식 아이콘 만들기 (seed icons)

- `gen_seed_icons.py` 가 `assets/icons/fmt-*.ico`(16·24·32·48·64·128·256)와 `fmt-*-128.png` 를 **처음부터 그림**으로 만듭니다
  (해바라기씨 모양 + 형식 글자 배지, 분할 조각 `fmt-split-*` 은 「1/n」 칩). 바깥 그림·아이콘 묶음을 쓰지 않습니다.
- 라이선스: 앱과 같은 **MIT** (Copyright (c) 2026 Wholog). 배지 글자는 Nunito 글꼴(SIL Open Font License 1.1)로 그려 넣습니다 — 글꼴 파일은 저장소·프로그램에 들어가지 않습니다.
  다른 위치의 글꼴은 `HZ_ICON_FONT=/경로/Nunito.ttf` 로.
- 스크립트는 자기 폴더에만 씁니다. 만든 뒤 `assets/icons/` 로 같은 이름 그대로 복사 (연결 대응: build.rs 의 fmt-* 목록, 분할은 fmt-split-*).
- 앱 아이콘(`assets/icons/logo_master.png`, app.ico)은 이 스크립트와 상관없습니다.
- `assets/tidy/hamster_search_{256,128,64}.png`: 압축 파일 정리 「찾는 중」 자리 그림 (스크립트의 `export_hamster` 가 원본 그림에서 오려 냅니다).
