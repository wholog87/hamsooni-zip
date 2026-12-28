//! 6: 압축 일꾼(스레드)을 메모리 안에서 안전하게 만들기.
//!

//! * 일꾼 만들기가 실패하면(스레드를 더 못 만드는 PC) 만들어진 만큼으로 계속한다. 하나도 못 만들면 부른 쪽이 정함.
//! * 메모리 예산 = min(지금 남은 RAM, 전체 RAM/8). 일꾼 수에만 쓴다 — 사전 크기·조각 크기는 그대로라 결과 바이트는 같다.
//! * 예산 안이라도 실제로 메모리를 잡을 수 없으면(try_reserve 실패) 일꾼을 반으로 줄여 다시 해 본다.
//!

//! 시험용 환경 변수 (윈도우가 아닌 시험 빌드에서만 읽음): `HZ_FAKE_SPAWN_LIMIT`(일꾼 n개까지만 만들어짐)
//! `HZ_FAKE_AVAIL_RAM`(남은 RAM 바이트), `HZ_FAKE_RESERVE_MAX`(한 번에 잡을 수 있는 최대 바이트).

use std::thread::Scope;

fn fake(name: &str) -> Option<u64> {
    if cfg!(windows) {
        return None;
    }
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok())
}

/// `n` 개까지 일꾼을 만들어 `f` 를 돌린다. 실제로 만든 수를 돌려준다 (만들기 실패에서 멈춤, 패닉 없음)
pub fn spawn_scoped<'scope, 'env, F>(s: &'scope Scope<'scope, 'env>, n: usize, f: &'scope F) -> usize
where
    F: Fn() + Sync + 'scope,
{
    let limit = fake("HZ_FAKE_SPAWN_LIMIT").map(|v| v as usize);
    let mut made = 0;
    for i in 0..n {
        if limit.is_some_and(|k| i >= k) {
            break;
        }
        match std::thread::Builder::new().spawn_scoped(s, f) {
            Ok(_) => made += 1,
            Err(_) => break,
        }
    }
    made
}

static MEM_CAP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// 상세 모드 7Z 메모리 한도(바이트). 0 이면 자동.
pub fn set_mem_cap_bytes(n: u64) {
    MEM_CAP.store(n, std::sync::atomic::Ordering::Relaxed);
}

/// 자동 예산에 사용자 한도를 씌운다. 한도가 있으면 그 아래로.
pub fn apply_mem_cap(auto: u64) -> u64 {
    let cap = MEM_CAP.load(std::sync::atomic::Ordering::Relaxed);
    if cap == 0 {
        auto
    } else {
        auto.min(cap).max(64 << 20)
    }
}

/// 일꾼 수를 정할 때 쓸 메모리 예산: min(남은 RAM, 전체 RAM/8), 적어도 256MB (일꾼은 적어도 1개라 이 바닥은 수만 정함)
pub fn mem_budget() -> u64 {
    let (total, avail) = crate::diag::sys::ram_now();
    let avail = fake("HZ_FAKE_AVAIL_RAM").or(avail);
    let part = total.map(|t| t / 8).unwrap_or(1 << 30);
    let auto = avail.map_or(part, |a| part.min(a)).max(256 << 20);
    apply_mem_cap(auto)
}

/// 일꾼 `n` 개가 하나에 `per` 바이트씩 쓸 메모리를 실제로 잡아 볼 수 있는지 (잡았다 바로 놓음). 안 되면 반으로 줄여 다시
pub fn fit_by_reserve(n: u64, per: u64) -> u64 {
    let max = fake("HZ_FAKE_RESERVE_MAX");
    let mut n = n.max(1);
    while n > 1 {
        let need = n.saturating_mul(per);
        let ok = match max {
            Some(m) => need <= m,
            None => usize::try_from(need).is_ok_and(|need| Vec::<u8>::new().try_reserve_exact(need).is_ok()),
        };
        if ok {
            break;
        }
        n /= 2;
    }
    n
}

/// 예산 안에서 둘 수 있는 일꾼 수 (대기 중인 몫 하나를 더 셈, 적어도 1)
pub fn by_mem(per: u64) -> u64 {
    (mem_budget() / per.max(1)).saturating_sub(1).max(1)
}

/// ZIP 일꾼 하나가 쓸 만한 메모리 (압축기 상태·버퍼·묶음 결과 몫을 넉넉히)
pub const ZIP_PER_WORKER: u64 = 32 << 20;

/// ZIP 일꾼 수를 메모리에 맞게 (결과 바이트는 일꾼 수와 상관없음)
pub fn zip_threads(want: usize) -> usize {
    let n = (want as u64).min(by_mem(ZIP_PER_WORKER));
    fit_by_reserve(n, ZIP_PER_WORKER) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserve_halves() {
        assert_eq!(fit_by_reserve(1, u64::MAX), 1);
        assert_eq!(fit_by_reserve(0, 10), 1);
        // 진짜로 잡을 수 있는 작은 양은 그대로
        assert_eq!(fit_by_reserve(4, 1 << 10), 4);
    }

    #[test]
    fn spawn_counts() {
        let hits = std::sync::atomic::AtomicUsize::new(0);
        let work = || {
            hits.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        };
        let made = std::thread::scope(|s| spawn_scoped(s, 3, &work));
        assert_eq!(made, 3);
        assert_eq!(hits.load(std::sync::atomic::Ordering::Relaxed), 3);
    }
}
