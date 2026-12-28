# lzma-rust2 0.25.0 — 햄순이zip 고침

원본: crates.io lzma-rust2 0.25.0 (Apache-2.0, LICENSE 그대로). 고친 곳은 '햄순이zip 고침' 주석.

1. `src/lib.rs` `HZ_WORKER_INIT` + `src/work_pool.rs` 일꾼 시작 때 호출 (2026-11-16, 3차-t):
   7Z 를 여러 스레드로 압축할 때(LZMA2 독립 조각) 일꾼 스레드가 보통 우선순위로 돌지 않고
   햄순이 작업 스레드와 같은 낮은 우선순위를 쓰게 하려고. 동작·출력 바이트는 그대로.

2. `src/work_pool.rs` 일꾼 만들기 실패 처리 (2026-11-18, 3zh):
   스레드를 더 못 만들면(만들기 오류) 이미 만든 일꾼 수로 계속한다. 하나도 못 만들었을 때만 원래처럼 오류.
   조각 나누기는 일꾼 수와 상관없어서 출력 바이트는 그대로. 시험용 `HZ_FAKE_SPAWN_LIMIT`(윈도우가 아닌 빌드만).

3. `src/enc/lzma2_writer.rs` `Lzma2Options::mt_prime` + `src/enc/lzma2_writer_mt.rs` (2026-11-18, 3zm):
   여러 스레드 쓰개에서 `mt_prime > 0` 이면 두 번째 조각부터 앞 데이터 끝 `mt_prime` 바이트(사전 크기까지)를
   미리 넣는 사전(preset_dict)으로 주고 사전을 비우지 않고 이어 쓴다(조각 첫 제어 바이트 0xC0 「상태+속성 새로」).
   한 덩어리를 여러 스레드로 압축해도 크기가 거의 안 늘고, 표준 LZMA2 라 7-Zip 으로 풀린다. 켜면 조각이 사전보다
   작아도 됨(자르지 않음). 일꾼의 창은 「미리 넣은 것 + 조각」 크기(선언한 사전은 그대로). 기본 0 = 원래 동작.
   출력은 조각 크기·mt_prime 로만 정해지고 일꾼 수와 상관없다 (tests/batch3zm.rs).

4. `src/enc/encoder.rs` + `src/enc/lzma2_writer.rs` + `src/lz/lz_encoder.rs` (2026-11-26):
   LZMA2 쓰개가 비압축 조각을 쓸 때 창이 사전보다 작으면(예: 4KiB 사전) 이미 밀려난 바이트를
   복사하려다 덧셈이 넘쳤다. `LzmaEncoder` 창을 `get_extra_size_before`(최소 64KiB)까지 키우고,
   그래도 창 밖이면 패닉 대신 입출력 오류를 돌린다.
