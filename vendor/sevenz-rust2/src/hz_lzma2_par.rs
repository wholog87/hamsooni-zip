//! HAMSOONI: 메모리 상한이 있는 LZMA2 병렬 풀기.
//!
//! 7-Zip 이 여러 스레드로 만든 LZMA2 줄기는 일정 크기(보통 사전의 4배)마다 사전을 비우고 다시 시작한다
//! (조종 바이트 0xE0 이상 또는 0x01). 그런 「독립 단위」는 앞 단위 없이 풀 수 있어서 동시에 풀 수 있다.
//! lzma-rust2 의 `Lzma2ReaderMt` 는 단위 크기에 상한이 없어 사전을 한 번도 비우지 않은 줄기(한 스레드로 만든 것)에서
//! 줄기 전체를 메모리에 올렸다(4.4GB → 8.9GB). 여기서는:
//! - 단위마다 「압축 크기 + 풀린 크기 + 사전」 을 비용으로 세고, 동시에 들고 있는 비용 합이 `budget` 을 넘지 않게 한다.
//! - 한 단위가 `budget / 2` 나 「사전 × 4 + 2MB」 를 넘으면 그 단위부터 끝까지는 한 줄 풀기(사전만큼만 메모리)로 바꾼다.
//! - 결과는 언제나 원래 순서대로 내보낸다. 단위 안의 데이터 오류는 그 자리에서 오류로 알린다(앞 단위 데이터는 이미 나감).
//! 풀린 바이트는 한 줄 `Lzma2Reader` 와 똑같다(시험: tests/batch3r.rs, 7z 병렬/한 줄 비교).

use std::collections::BTreeMap;
use std::io::{self, Chain, Cursor, Read};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread;

use lzma_rust2::Lzma2Reader;

/// 병렬 풀기가 동시에 들고 있을 바이트 상한 (햄순이zip 이 정함, 기본 512MiB)
pub static PAR_BUDGET: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(512 << 20);

/// 일꾼 스레드를 만들 때 부르는 갈고리 (만드는 쪽 스레드에서 불리고, 돌려준 함수는 새 스레드에서 처음에 불림).
/// 햄순이zip 은 이것으로 일꾼의 CPU 우선순위를 작업 스레드와 같게 맞춘다.
pub static THREAD_START_HOOK: OnceLock<fn() -> Box<dyn FnOnce() + Send>> = OnceLock::new();

/// 사전과 상관없이 병렬로 둘 단위 크기 하한 (햄순이zip 압축의 조각 상한 CHUNK_HI_MIN 과 같음)
pub const UNIT_OUT_MIN: u64 = 16 << 20;

type Job = (u64, Vec<u8>, usize, u32);
type Done = (u64, io::Result<Vec<u8>>);

enum Scan {
    Unit(Vec<u8>, usize),
    TooBig(Vec<u8>),
    End,
}

/// 메모리 상한이 있는 LZMA2 병렬 읽기 (독립 단위를 일꾼들이 풀고, 순서대로 내보냄)
pub struct Lzma2Par<R: Read> {
    inner: Option<R>,
    dict: u32,
    workers: usize,
    budget: u64,
    job_tx: Option<mpsc::Sender<Job>>,
    job_rx: Arc<Mutex<mpsc::Receiver<Job>>>,
    done_tx: mpsc::Sender<Done>,
    done_rx: mpsc::Receiver<Done>,
    spawned: usize,
    next_dispatch: u64,
    next_return: u64,
    /// 보냈지만 아직 다 읽히지 않은 단위의 비용
    costs: BTreeMap<u64, u64>,
    cost_sum: u64,
    ready: BTreeMap<u64, io::Result<Vec<u8>>>,
    cur: Cursor<Vec<u8>>,
    cur_seq: Option<u64>,
    held: Option<(Vec<u8>, usize)>,
    pending_ctrl: Option<u8>,
    eof: bool,
    serial_prefix: Option<Vec<u8>>,
    serial: Option<Box<Lzma2Reader<Chain<Cursor<Vec<u8>>, R>>>>,
    failed: Option<io::ErrorKind>,
    /// 병렬로 푼 단위 수 (시험용)
    pub units: u64,
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.to_string())
}

impl<R: Read> Lzma2Par<R> {
    /// `workers` 는 2 이상, `budget` 은 동시에 들고 있을 바이트 상한
    pub fn new(inner: R, dict: u32, workers: u32, budget: u64) -> Self {
        let (job_tx, job_rx) = mpsc::channel::<Job>();
        let (done_tx, done_rx) = mpsc::channel::<Done>();
        Lzma2Par {
            inner: Some(inner),
            dict,
            workers: (workers as usize).clamp(1, 64),
            budget: budget.max(16 << 20),
            job_tx: Some(job_tx),
            job_rx: Arc::new(Mutex::new(job_rx)),
            done_tx,
            done_rx,
            spawned: 0,
            next_dispatch: 0,
            next_return: 0,
            costs: BTreeMap::new(),
            cost_sum: 0,
            ready: BTreeMap::new(),
            cur: Cursor::new(Vec::new()),
            cur_seq: None,
            held: None,
            pending_ctrl: None,
            eof: false,
            serial_prefix: None,
            serial: None,
            failed: None,
            units: 0,
        }
    }

    fn unit_dict(&self, out_len: usize) -> u32 {
        // 독립 단위 안에서는 거리가 단위 길이를 넘을 수 없으므로 사전을 단위 크기로 줄여도 같다
        let need = (out_len.max(4096) as u64).min(self.dict as u64);
        need as u32
    }

    fn cost(&self, in_len: usize, out_len: usize) -> u64 {
        in_len as u64 + out_len as u64 + self.unit_dict(out_len) as u64
    }

    fn read_exact_in(&mut self, buf: &mut [u8]) -> io::Result<()> {
        self.inner.as_mut().expect("inner").read_exact(buf)
    }

    /// 다음 독립 단위 하나를 읽어 모은다 (조종 바이트 단위로 헤더만 보고 크기를 셈)
    fn scan(&mut self) -> io::Result<Scan> {
        let mut buf: Vec<u8> = Vec::new();
        let mut out: usize = 0;
        let cap = self.budget / 2;
        // 7-Zip 의 여러 스레드 LZMA2 는 독립 단위를 사전의 4배(1MB~256MB, 1MB 단위로 올림)로 만든다.
        // 그보다 긴 단위는 한 스레드로 만든 줄기로 보고 일찍 한 줄 풀기로 바꿔 쌓아 두는 메모리를 줄인다.
        // 햄순이zip 은 큰 자료에서 조각 수를 줄이려 작은 사전에도 조각을 16MiB 까지 키우므로 (사전 64KiB·1GiB 면 4MiB)
        // 그 크기까지는 병렬로 둔다. 예전 상한(사전 64KiB → 3MiB)에서는 첫 조각부터 한 줄 풀기가 되어 1코어로만 풀었음
        let out_cap = ((self.dict as u64 * 4).clamp(1 << 20, 256 << 20).max(UNIT_OUT_MIN) + (2 << 20)) as usize;
        loop {
            let ctrl = match self.pending_ctrl.take() {
                Some(c) => c,
                None => {
                    let mut b = [0u8; 1];
                    match self.inner.as_mut().expect("inner").read(&mut b) {
                        Ok(0) => {
                            self.eof = true;
                            break;
                        }
                        Ok(_) => b[0],
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(e) => return Err(e),
                    }
                }
            };
            if ctrl == 0 {
                self.eof = true;
                break;
            }
            let indep = ctrl >= 0xE0 || ctrl == 0x01;
            if indep && !buf.is_empty() {
                self.pending_ctrl = Some(ctrl);
                break;
            }
            if buf.is_empty() && !indep {
                // 첫 단위가 사전 초기화로 시작하지 않음 → 한 줄 풀기가 알맞은 오류를 내게 넘김
                buf.push(ctrl);
                return Ok(Scan::TooBig(buf));
            }
            buf.push(ctrl);
            let start = buf.len();
            let (data_len, unpacked) = if ctrl >= 0x80 {
                let hl = if ctrl >= 0xC0 { 5 } else { 4 };
                buf.resize(start + hl, 0);
                let mut h = [0u8; 5];
                self.read_exact_in(&mut h[..hl])?;
                buf[start..start + hl].copy_from_slice(&h[..hl]);
                let u = (((ctrl & 0x1F) as usize) << 16) + u16::from_be_bytes([h[0], h[1]]) as usize + 1;
                (u16::from_be_bytes([h[2], h[3]]) as usize + 1, u)
            } else if ctrl <= 0x02 {
                let mut h = [0u8; 2];
                self.read_exact_in(&mut h)?;
                buf.extend_from_slice(&h);
                let n = u16::from_be_bytes(h) as usize + 1;
                (n, n)
            } else {
                return Err(bad("corrupted input data (LZMA2:2)"));
            };
            let at = buf.len();
            buf.resize(at + data_len, 0);
            let mut tmp = std::mem::take(&mut buf);
            let r = self.read_exact_in(&mut tmp[at..]);
            buf = tmp;
            r?;
            out = out.saturating_add(unpacked);
            if out > out_cap || self.cost(buf.len(), out) > cap {
                return Ok(Scan::TooBig(buf));
            }
        }
        if buf.is_empty() {
            return Ok(Scan::End);
        }
        buf.push(0); // 단위 끝 표시 (일꾼의 Lzma2Reader 가 여기서 멈춤)
        Ok(Scan::Unit(buf, out))
    }

    fn spawn_worker(&mut self) {
        let rx = Arc::clone(&self.job_rx);
        let tx = self.done_tx.clone();
        let init = THREAD_START_HOOK.get().map(|h| h());
        thread::spawn(move || {
            if let Some(f) = init {
                f();
            }
            loop {
                let job = match rx.lock() {
                    Ok(g) => g.recv(),
                    Err(_) => return,
                };
                let Ok((seq, data, out_len, dict)) = job else { return };
                let mut r = Lzma2Reader::new(&data[..], dict, None);
                let mut v = Vec::with_capacity(out_len);
                let res = match r.read_to_end(&mut v) {
                    Ok(_) if v.len() == out_len => Ok(v),
                    Ok(_) => Err(bad("LZMA2 unit size mismatch")),
                    Err(e) => Err(e),
                };
                drop(data);
                if tx.send((seq, res)).is_err() {
                    return;
                }
            }
        });
        self.spawned += 1;
    }

    fn dispatch(&mut self, data: Vec<u8>, out_len: usize) {
        let c = self.cost(data.len(), out_len);
        let seq = self.next_dispatch;
        self.next_dispatch += 1;
        self.costs.insert(seq, c);
        self.cost_sum += c;
        if self.spawned < self.workers && self.spawned < self.costs.len() {
            self.spawn_worker();
        }
        let d = self.unit_dict(out_len);
        if let Some(tx) = &self.job_tx {
            let _ = tx.send((seq, data, out_len, d));
        }
        self.units += 1;
    }

    /// 예산 안에서 앞으로 풀 단위를 미리 보낸다
    fn pump(&mut self) -> io::Result<()> {
        loop {
            if self.serial_prefix.is_some() || self.serial.is_some() {
                return Ok(());
            }
            if self.held.is_none() {
                if self.eof || self.costs.len() > self.workers {
                    return Ok(());
                }
                match self.scan()? {
                    Scan::Unit(d, o) => self.held = Some((d, o)),
                    Scan::TooBig(d) => {
                        self.serial_prefix = Some(d);
                        return Ok(());
                    }
                    Scan::End => return Ok(()),
                }
            }
            let (in_len, out_len) = self.held.as_ref().map(|(d, o)| (d.len(), *o)).unwrap_or((0, 0));
            let c = self.cost(in_len, out_len);
            if !self.costs.is_empty() && (self.cost_sum + c > self.budget || self.costs.len() > self.workers) {
                return Ok(());
            }
            let (d, o) = self.held.take().expect("held");
            self.dispatch(d, o);
        }
    }

    fn release_cur(&mut self) {
        if let Some(s) = self.cur_seq.take() {
            if let Some(c) = self.costs.remove(&s) {
                self.cost_sum -= c;
            }
        }
        self.cur = Cursor::new(Vec::new());
    }
}

impl<R: Read> Read for Lzma2Par<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if let Some(k) = self.failed {
            return Err(io::Error::new(k, "LZMA2 decode failed earlier"));
        }
        loop {
            let n = self.cur.read(buf)?;
            if n > 0 {
                return Ok(n);
            }
            self.release_cur();
            if let Some(s) = self.serial.as_mut() {
                return s.read(buf);
            }
            if let Err(e) = self.pump() {
                self.failed = Some(e.kind());
                return Err(e);
            }
            if let Some(r) = self.ready.remove(&self.next_return) {
                match r {
                    Ok(v) => {
                        self.cur = Cursor::new(v);
                        self.cur_seq = Some(self.next_return);
                        self.next_return += 1;
                        continue;
                    }
                    Err(e) => {
                        // 이 단위 앞의 데이터는 이미 다 나갔음. 여기서 멈춤
                        self.failed = Some(e.kind());
                        return Err(e);
                    }
                }
            }
            if self.costs.contains_key(&self.next_return) {
                match self.done_rx.recv() {
                    Ok((seq, r)) => {
                        self.ready.insert(seq, r);
                    }
                    Err(_) => return Err(io::Error::other("LZMA2 workers stopped")),
                }
                continue;
            }
            if let Some(p) = self.serial_prefix.take() {
                let inner = self.inner.take().expect("inner");
                self.serial = Some(Box::new(Lzma2Reader::new(Cursor::new(p).chain(inner), self.dict, None)));
                continue;
            }
            if self.held.is_some() {
                // 예산 때문에 기다리던 단위: 앞이 다 비었으니 보냄
                let (d, o) = self.held.take().expect("held");
                self.dispatch(d, o);
                continue;
            }
            return Ok(0);
        }
    }
}

impl<R: Read> Drop for Lzma2Par<R> {
    fn drop(&mut self) {
        // 일 보내는 쪽을 닫으면 일꾼은 지금 단위를 마치고 끝난다
        self.job_tx = None;
        // 아직 아무도 가져가지 않은 일은 버린다
        if let Ok(g) = self.job_rx.lock() {
            while g.try_recv().is_ok() {}
        }
    }
}
