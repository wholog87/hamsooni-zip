# Hamsooni patch of sevenz-rust2 0.25.0

- Original: sevenz-rust2 0.25.0, https://crates.io/crates/sevenz-rust2 (Apache-2.0, see LICENSE).
- src/reader.rs: `Crc32VerifyingReader` and `Crc32VerifyingPassthroughReader` report a CRC mismatch
  only once instead of on every later read. 0.25.0 drains each entry after the callback and re-raised the
  mismatch there, so "skip only the damaged file" could not continue to the next file of a solid block.
  The callback still always sees the error first; Hamsooni deletes that file and lists it as damaged.
- Nothing else changed.

## 고침 2 — Deflate64 풀기 (3차-q X10)

- `Cargo.toml`: `deflate64` 기능(선택 의존성 `deflate64 0.1.12`, MIT, zip 크레이트가 이미 쓰는 것과 같은 판) 추가.
- `src/decoder.rs`: `EncoderMethod::ID_DEFLATE64` (04 01 09) → `deflate64::Deflate64Decoder`. 풀기만, 만들기는 없음.


## 고침 3 — 같은 CRC 를 두 번 검사하지 않기 (3차-q N2 시험에서 발견)

- `src/reader.rs` `build_decode_stack`: 블록에 데이터 줄기가 하나뿐일 때 그 항목의 CRC 를 블록 단계에서도 한 번 더
  검사하던 부분을 뺐다. 같은 값은 항목 단계(`Crc32VerifyingPassthroughReader`)에서 그대로 검사한다.
  두 번 검사하면 비솔리드 7z 에서 '손상된 파일만 빼고 풀기' 가 그 항목을 넘긴 뒤 블록 단계가 같은 오류를 다시 내 전체가 멈췄다.

## 고침 4 — 메모리 상한이 있는 LZMA2 병렬 풀기 (3차-r)

- 새 파일 `src/hz_lzma2_par.rs` (`Lzma2Par`), `src/lib.rs` 에 `pub mod hz_lzma2_par`.
- `src/decoder.rs`: 스레드 수가 2 이상일 때 lzma-rust2 `Lzma2ReaderMt` 대신 `Lzma2Par` 를 쓴다.
  `Lzma2ReaderMt` 는 독립 단위(사전 초기화 0xE0↑·0x01) 크기에 상한이 없어, 한 스레드로 만든 줄기에서 줄기 전체를
  메모리에 올렸다(3차-8). `Lzma2Par` 는 단위마다 (압축 + 풀린 크기 + 사전) 을 세어 합이 `PAR_BUDGET` 을 넘지 않게 하고,
  단위가 `PAR_BUDGET/2` 또는 「사전×4(1~256MB)+2MB」 를 넘으면 그 자리부터 한 줄 `Lzma2Reader` 로 바꾼다.
  결과는 늘 원래 순서, 바이트는 한 줄 풀기와 같다 (tests/batch3r.rs r3_*).
- `THREAD_START_HOOK`: 일꾼 스레드를 만들 때 햄순이zip 이 CPU 우선순위를 작업 스레드와 같게 맞추는 갈고리.
- 햄순이zip 은 블록이 하나뿐(고체)일 때만 스레드 수를 min(CPU, 4) 로 주고, 블록 여럿을 나눠 풀 때는 1 (`src/extract.rs`).

## 고침 5 — 조각 크기가 있으면 일꾼 1개여도 여러 스레드용 LZMA2 쓰개 (3차-u x)

- `src/encoder.rs` `ID_LZMA2`: 스레드 수가 0·1 이어도 `chunk_size` 가 정해져 있으면 `Lzma2WriterMt` 를 쓴다.
  한 줄 `Lzma2Writer` 는 조각을 '쓴 양이 조각 크기를 넘은 다음' 에 끊어서 경계가 달랐다. 이제 일꾼 수(1·2·N, 빠른 압축 끔)와
  상관없이 결과 바이트가 같고, 빠른 압축을 꺼도 풀 때는 조각마다 동시에 풀 수 있다 (tests/batch3u_fast.rs).

## 고침 6 — 사전을 미리 채우는 조각 (3zm)

- `src/encoder_options.rs` `Lzma2Options::set_primed_chunks(chunk, prime)`: 조각 크기를 사전 크기로 올리지 않고 그대로 두고
  lzma-rust2 `mt_prime` 을 켠다 (lzma-rust2 HAMSOONI.md 3번). 햄순이는 7Z 최대·큰 솔리드에서 일꾼이 충분할 때만 씀.

## 고침 7 — 블록 앞쪽을 그대로 두고 뒤만 다시 압축 (3zr)

- `src/writer.rs` `ArchiveWriter::push_resumed_block` + `ResumePoint`, `src/encoder_options.rs`
  `Lzma2Options::set_preset_dict` / `is_single_stream`: 한 줄 LZMA2 블록에서 앞쪽 조각(경계까지)을 원래 압축 바이트 그대로
  복사하고, 그 뒤 데이터만 앞 사전을 미리 넣은 쓰개(0xC0 「상태·속성 새로」, 사전 안 비움)로 이어 압축한다.
  표준 LZMA2 이라 7-Zip 으로 풀린다. 앞 항목들의 크기·CRC 는 원래 값 그대로, 뒤 항목은 읽은 데이터로 새로 센다.
  파일 하나를 지울 때 솔리드 블록 전체를 다시 압축하지 않게 하려고 (햄순이zip `src/sevenzedit.rs`).


## 고침 4 — 암호를 버릴 때 0 으로 덮기 (2026-12-06, 예약 백업 암호 묶음)

- `src/encryption/password.rs`: `Password` 에 `Drop` 을 넣어, 버릴 때 안쪽 바이트를 0 으로 덮는다(volatile 쓰기). 다른 동작은 그대로.
