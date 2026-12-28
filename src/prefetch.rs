//! 작은 파일 미리 읽기: TAR·7Z 압축은 파일을 차례로 한 줄로 읽는다. 앞으로 읽을 작은 파일을 일꾼이 먼저 열어 읽어 두면
//! 윈도우에서 파일마다 여는 시간(백신 검사 포함)이 겹친다. 읽는 순서·내용은 그대로라 결과 바이트가 같다.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};

use crate::model::Control;

/// 이보다 큰 파일은 미리 읽지 않음 (읽어 보니 커졌으면 쓰는 쪽이 직접 연다)
pub const MAX_FILE: u64 = 256 << 10;
/// 한 번에 앞서 읽어 두는 파일 수
const AHEAD: usize = 256;
/// 한 번에 들고 있는 미리 읽은 데이터 상한
const MAX_HELD: u64 = 32 << 20;
/// 이보다 파일이 적으면 미리 읽지 않음
pub const MIN_FILES: usize = 256;

pub enum Got {
    /// 미리 읽은 내용 (끝까지)
    Data(Vec<u8>),
    /// 미리 읽기에서 난 열기·읽기 오류 (직접 열 때와 같은 오류)
    Err(std::io::Error),
    /// 미리 읽지 않음 (큰 파일·멈춤) → 쓰는 쪽이 직접 연다
    Open,
}

struct State {
    ready: HashMap<usize, Got>,
    /// 일꾼이 지금 읽는 중인 번호
    busy: std::collections::HashSet<usize>,
    next_job: usize,
    /// 쓰는 쪽이 요청한 가장 큰 번호. 이보다 앞의 남은 것은 버린다 (다시 요청하면 직접 열기)
    passed: usize,
    held: u64,
    stop: bool,
}

struct Shared {
    paths: Vec<PathBuf>,
    st: Mutex<State>,
    cv: Condvar,
}

pub struct Prefetch {
    sh: Arc<Shared>,
    workers: Vec<std::thread::JoinHandle<()>>,
}

fn lock(sh: &Shared) -> std::sync::MutexGuard<'_, State> {
    sh.st.lock().unwrap_or_else(|p| p.into_inner())
}

fn read_small(p: &std::path::Path) -> Got {
    use std::io::Read;
    let f = match crate::compress::open_shared(p) {
        Ok(f) => f,
        Err(e) => return Got::Err(e),
    };
    let mut v = Vec::new();
    match f.take(MAX_FILE + 1).read_to_end(&mut v) {
        Ok(_) if v.len() as u64 > MAX_FILE => Got::Open,
        Ok(_) => Got::Data(v),
        Err(e) => Got::Err(e),
    }
}

impl Prefetch {
    /// `paths` 는 쓰는 쪽이 읽을 순서. 일꾼 `threads` 명 (0 이면 미리 읽지 않음)
    pub fn start(paths: Vec<PathBuf>, threads: usize, ctl: &Control) -> Prefetch {
        let sh = Arc::new(Shared { paths, st: Mutex::new(State { ready: HashMap::new(), busy: Default::default(), next_job: 0, passed: 0, held: 0, stop: false }), cv: Condvar::new() });
        let mut workers = Vec::new();
        let prio = crate::platform::current_thread_priority();
        for _ in 0..threads {
            let sh2 = sh.clone();
            let ctl = ctl.clone();
            let w = std::thread::Builder::new().spawn(move || {
                crate::platform::set_current_thread_priority(prio.min(crate::platform::WORKER_THREAD_PRIORITY));
                loop {
                    let k = {
                        let mut g = lock(&sh2);
                        loop {
                            if g.stop || g.next_job >= sh2.paths.len() {
                                return;
                            }
                            if ctl.is_cancelled() {
                                g.stop = true;
                                sh2.cv.notify_all();
                                return;
                            }
                            if g.next_job < g.passed + AHEAD && g.held < MAX_HELD {
                                break;
                            }
                            g = sh2.cv.wait(g).unwrap_or_else(|p| p.into_inner());
                        }
                        let k = g.next_job;
                        g.next_job += 1;
                        g.busy.insert(k);
                        k
                    };
                    let got = read_small(&sh2.paths[k]);
                    let mut g = lock(&sh2);
                    g.busy.remove(&k);
                    if k >= g.passed {
                        if let Got::Data(d) = &got {
                            g.held += d.len() as u64;
                        }
                        g.ready.insert(k, got);
                    }
                    sh2.cv.notify_all();
                }
            });
            if let Ok(w) = w {
                workers.push(w);
            }
        }
        if workers.is_empty() {
            lock(&sh).stop = true;
        }
        Prefetch { sh, workers }
    }

    /// `k` 번째 파일 (start 에 준 순서). 아직이면 기다림. 미리 읽지 못하면 `Got::Open`
    pub fn take(&self, k: usize) -> Got {
        let mut g = lock(&self.sh);
        if k >= g.passed {
            g.passed = k;
            g.next_job = g.next_job.max(k);
            let stale: Vec<usize> = g.ready.keys().copied().filter(|&i| i < k).collect();
            for i in stale {
                if let Some(Got::Data(d)) = g.ready.remove(&i) {
                    g.held = g.held.saturating_sub(d.len() as u64);
                }
            }
            self.sh.cv.notify_all();
        }
        loop {
            if let Some(got) = g.ready.remove(&k) {
                if let Got::Data(d) = &got {
                    g.held = g.held.saturating_sub(d.len() as u64);
                }
                self.sh.cv.notify_all();
                return got;
            }
            let coming = g.busy.contains(&k) || (k >= g.next_job && !g.stop && !self.workers.is_empty());
            if !coming {
                return Got::Open;
            }
            g = self.sh.cv.wait(g).unwrap_or_else(|p| p.into_inner());
        }
    }
}

impl Drop for Prefetch {
    fn drop(&mut self) {
        {
            let mut g = lock(&self.sh);
            g.stop = true;
            self.sh.cv.notify_all();
        }
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(tag: &str, n: usize) -> (PathBuf, Vec<PathBuf>) {
        let dir = std::env::temp_dir().join(format!("hz-pf-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut v = Vec::new();
        for i in 0..n {
            let p = dir.join(format!("f{i}"));
            std::fs::write(&p, vec![(i % 251) as u8; i % 3000]).unwrap();
            v.push(p);
        }
        (dir, v)
    }

    /// 순서대로 받으면 내용이 같고, 없는 파일은 직접 열 때와 같은 오류, 커진 파일은 직접 열기로
    #[test]
    fn prefetch_in_order_with_errors_and_big() {
        let (dir, mut paths) = setup("order", 1000);
        paths[10] = dir.join("missing");
        std::fs::write(&paths[20], vec![1u8; MAX_FILE as usize + 1]).unwrap();
        let pf = Prefetch::start(paths.clone(), 4, &Control::new());
        for (i, p) in paths.iter().enumerate() {
            match pf.take(i) {
                Got::Data(d) => assert_eq!(d, std::fs::read(p).unwrap(), "f{i}"),
                Got::Err(e) => {
                    assert_eq!(i, 10);
                    assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
                }
                Got::Open => assert_eq!(i, 20),
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 건너뛰며 받아도 멈추지 않고, 취소하면 기다리지 않고 직접 열기로
    #[test]
    fn prefetch_skips_and_cancel_do_not_hang() {
        let (dir, paths) = setup("skip", 2000);
        let pf = Prefetch::start(paths.clone(), 3, &Control::new());
        for i in (0..2000).step_by(300) {
            assert!(matches!(pf.take(i), Got::Data(_)), "{i}");
        }
        drop(pf);
        let ctl = Control::new();
        ctl.cancel();
        let pf = Prefetch::start(paths.clone(), 2, &ctl);
        for i in 0..2000 {
            let _ = pf.take(i);
        }
        let pf0 = Prefetch::start(paths, 0, &Control::new());
        assert!(matches!(pf0.take(0), Got::Open));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
