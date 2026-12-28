// Added by the Hamsooni Zip project, 2026-11: thin C API so Rust can call the 7-Zip decoder (extract only).
// 햄순이zip 용 얇은 C 인터페이스 (7-Zip 의 읽기 엔진을 Rust 에서 부르기 위함). 읽기 전용, 네트워크·파일 시스템 접근 없음:
// 입력은 Rust 가 주는 read(pos) 콜백, 출력은 Rust 가 주는 write 콜백뿐이다.
#ifndef HZ7_H
#define HZ7_H
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

typedef struct hz7_stream {
  void *user;
  uint64_t size;
  /* 0 = 성공. *got 에 읽은 바이트 수 */
  int (*read)(void *user, uint64_t pos, void *buf, uint32_t len, uint32_t *got);
} hz7_stream;

typedef struct hz7_item {
  const char *path;     /* UTF-8, 다음 hz7_item 호출 전까지 유효 */
  uint64_t size;        /* 모르면 UINT64_MAX */
  uint64_t packsize;
  int32_t isdir;
  int32_t islink;       /* 심볼릭/하드 링크, 재해석 지점 */
  int32_t encrypted;
  int32_t skip;         /* 대체 스트림·anti 항목 등 풀지 않음 */
  int64_t mtime_unix;   /* 초, 없으면 INT64_MIN */
  uint32_t attrib;
} hz7_item;

typedef struct hz7_sink {
  void *user;
  int (*begin)(void *user, uint32_t index);
  /* 0 이면 계속, 아니면 중단 */
  int (*write)(void *user, uint32_t index, const void *data, uint32_t len);
  /* res: 0=OK 1=지원 안 하는 방식 2=데이터 오류 3=CRC 오류 4=사용 불가 5=예상치 못한 끝 6=뒤에 데이터 7=아카이브 아님 8=헤더 오류 9=암호 틀림 */
  int (*end)(void *user, uint32_t index, int res);
} hz7_sink;

/* err: 0 성공, 1 이 엔진이 모르는 형식, 2 암호 필요, 3 암호 틀림, 4 그 밖의 오류 */
void *hz7_open(const hz7_stream *s, const char *name_hint, const char *force_fmt, const char *password, int try_all,
               char *fmt_out, int fmt_cap, int *err);
uint32_t hz7_count(void *h);
int hz7_get_item(void *h, uint32_t idx, hz7_item *out);
/* 반환: 0 성공, 1 중단됨, 2 암호 틀림/필요, 3 그 밖의 오류 */
int hz7_extract(void *h, const uint32_t *idx, uint32_t n, const hz7_sink *sink, const char *password);
void hz7_close(void *h);
/* 옛 이름 글자 고르기: 이 스레드에서 시스템 코드 페이지(ANSI/OEM) 대신 이름 바이트를 UTF-8 로 바꿀 함수.
   반환: out 에 쓴 바이트 수, 음수면 원래 방식. NULL 이면 끔 */
typedef int (*hz7_name_fn)(void *user, const char *raw, uint32_t len, char *out, uint32_t cap);
void hz7_set_name_fn(hz7_name_fn fn, void *user);
/* 지원 형식 이름들(디버그/문서용), 공백으로 구분 */
const char *hz7_formats(void);

#ifdef __cplusplus
}
#endif
#endif
