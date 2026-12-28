//! 햄순이zip 코어 라이브러리 (UI 와 완전히 분리 → Linux 에서도 단위 테스트 가능).
//!

//! 원칙: 네트워크 코드 없음 / 로그·텔레메트리 없음 / 상주 스레드 없음 /
//! 임시 파일은 전용 폴더(실행마다 하위 폴더 + 잠금 파일)에만 만들고 즉시 지움.
#![forbid(unsafe_op_in_unsafe_fn)]
#![cfg_attr(test, allow(clippy::field_reassign_with_default))]
// 설계상 그대로 두는 모양 lint: 반환 묶음 타입·인자 많은 내부 함수·큰 열거형·암호 루프의 인덱스 순회
#![allow(clippy::type_complexity, clippy::too_many_arguments, clippy::large_enum_variant, clippy::needless_range_loop)]

pub mod helpfmt;
pub mod le;
pub mod seekbuf;
pub mod browse;
pub mod casefold;
pub mod cli;
pub mod cloud;
pub mod ctxmenu;
pub mod devdirs;
pub mod desktop;
pub mod dragout;
pub mod compress;
pub mod gpsstrip;
pub mod zippar;
pub mod pdeflate;
mod deflate_join;
pub mod libdeflatezip;
mod tarwrite;
pub mod regquery;
pub mod prefetch;
pub mod ziprepair;
pub mod zipsalvage;
pub mod storeguess;
pub mod bcjguess;
#[cfg(not(feature = "store"))]
pub mod win11menu;
pub mod diag;
pub mod engine;
pub mod streamcodec;
pub mod error;
pub mod iso;
pub mod localfs;
pub mod favplace;
pub mod extract;
pub mod limits;
pub mod mem;
pub mod workers;
pub mod model;
pub mod modify;
pub mod indexold;
pub mod safemove;
pub mod sfx;
pub mod open;
pub mod props;
pub mod pathsafe;
pub mod platform;
pub mod preview;
pub mod secret;
pub mod clockfmt;
pub mod settings;
pub mod expert;
pub mod openwith;
pub mod videothumb;
pub mod docpreview;
pub mod doccrypt;
pub mod doctext;
pub mod settings_json;
pub mod hzset;
pub mod i18n;
pub mod josa;
pub mod source;
pub mod rar;
pub mod tarfmt;
pub mod tarfix;
pub mod zipspan;
pub mod zipname;
pub mod undo;
pub mod zipstrong;
pub mod a11y;
pub mod notices;
pub mod noticelog;
pub mod runmark;
pub mod terms;
pub mod tidy;
pub mod tone;
#[cfg(not(feature = "store"))]
pub mod newhome;
#[cfg(feature = "store")]
#[path = "newhome_store.rs"]
pub mod newhome;
pub mod edition;
pub mod namesuggest;
pub mod compare;
pub mod avscan;
pub mod receipt;
pub mod savedest;
pub mod sendcheck;
pub mod backupnote;
pub mod schedule;
pub mod schedpw;
pub mod lock;
pub mod sizeguess;
pub mod tempdir;
pub mod editlock;
pub mod destlock;
pub mod zipfast;
pub mod sevenzedit;
pub mod cleaninfo;
pub mod results;
pub mod risky;
pub mod verify;
pub mod prof;

pub use error::{Error, Result};
pub use limits::Limits;
