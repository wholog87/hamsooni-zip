//! 풀기 단계별 시간 재기 (측정 전용). 환경 변수 `HZ_PROF=보고서.txt` 일 때만 켜지고, 꺼져 있으면 시각을 읽지 않는다.
//! 여러 일꾼이 쓴 시간은 더해서 적는다(벽시계 시간이 아니라 일한 시간의 합).
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

#[derive(Clone, Copy)]
pub enum Stage { Preflight, Open, Mkdir, Create, Read, Write, SetTime, CloseWait, CloseHandle, CloseFinish, FolderTimes, Place, Motw, Attrs, AvCheck, Cleanup }
const NAMES: [&str; 16] = ["preflight", "open_archive", "mkdir_parents", "create_file", "decompress_crc", "write", "set_time", "close_queue_wait", "close_handle(workers)", "close_finish_wait", "folder_times", "place(rename/copy)", "motw", "attrs", "av_check", "cleanup_temp"];
static NS: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];
static CNT: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];

pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("HZ_PROF").is_some())
}

/// 재기 시작 (꺼져 있으면 None, 비용 없음)
#[inline]
pub fn start() -> Option<Instant> {
    if on() { Some(Instant::now()) } else { None }
}

#[inline]
pub fn add(s: Stage, t: Option<Instant>) {
    if let Some(t) = t {
        NS[s as usize].fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
        CNT[s as usize].fetch_add(1, Ordering::Relaxed);
    }
}

/// 보고서 쓰기 (줄마다: 단계 \t 초 \t 횟수)
pub fn dump(wall: f64, extra: &str) {
    let Some(p) = std::env::var_os("HZ_PROF") else { return };
    let mut s = format!("wall\t{wall:.3}\t1\n");
    for (i, n) in NAMES.iter().enumerate() {
        let ns = NS[i].load(Ordering::Relaxed);
        if ns > 0 {
            s.push_str(&format!("{n}\t{:.3}\t{}\n", ns as f64 / 1e9, CNT[i].load(Ordering::Relaxed)));
        }
    }
    s.push_str(extra);
    let _ = std::fs::write(p, s);
}
