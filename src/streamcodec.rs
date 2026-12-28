//! 오래된/덜 흔한 "바깥 압축" 읽기기: 유닉스 compress(.Z, LZW), lzip(.lz), 구형 .lzma(LZMA-alone), LZ4 프레임(.lz4).
//! 모두 스트리밍(읽는 만큼만 풀기)이라 메모리는 사전 크기 정도만 쓰고, 풀려 나오는 양은 호출한 쪽(Guard/Sink)이 센다.
use std::io::{self, BufRead, Read};

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.to_string())
}

// ------------------------------------------------------------------ .Z (compress, LZW)

pub struct ZReader<R: Read> {
    inner: R,
    buf: Vec<u8>,
    base: u64, // buf[0] 의 데이터 시작 기준 바이트 위치
    bitpos: u64,
    group_start: u64,
    eof: bool,
    maxbits: u32,
    block: bool,
    n_bits: u32,
    maxcode: u32,
    free_ent: u32,
    maxmaxcode: u32,
    oldcode: i32,
    finchar: u8,
    prefix: Vec<u16>,
    suffix: Vec<u8>,
    out: Vec<u8>,
    outpos: usize,
    done: bool,
}

impl<R: Read> ZReader<R> {
    pub fn new(mut inner: R) -> io::Result<Self> {
        let mut h = [0u8; 3];
        inner.read_exact(&mut h)?;
        if h[0] != 0x1f || h[1] != 0x9d {
            return Err(bad(".Z 파일 시작 표시가 아니에요"));
        }
        let maxbits = (h[2] & 0x1f) as u32;
        if !(9..=16).contains(&maxbits) || h[2] & 0x60 != 0 {
            return Err(bad(".Z 형식을 지원하지 않아요"));
        }
        let block = h[2] & 0x80 != 0;
        Ok(Self {
            inner,
            buf: Vec::new(),
            base: 0,
            bitpos: 0,
            group_start: 0,
            eof: false,
            maxbits,
            block,
            n_bits: 9,
            maxcode: (1 << 9) - 1,
            free_ent: if block { 257 } else { 256 },
            maxmaxcode: 1 << maxbits,
            oldcode: -1,
            finchar: 0,
            prefix: vec![0; 1 << 16],
            suffix: vec![0; 1 << 16],
            out: Vec::new(),
            outpos: 0,
            done: false,
        })
    }

    /// 비트 위치 `self.bitpos` 에서 n_bits 만큼 읽기. 데이터가 모자라면 None.
    fn get_code(&mut self) -> io::Result<Option<u32>> {
        let n = self.n_bits as u64;
        let last_byte = (self.bitpos + n - 1) / 8;
        while self.base + (self.buf.len() as u64) <= last_byte {
            if self.eof {
                return Ok(None);
            }
            // 앞쪽의 이미 쓴 바이트 정리
            let used = ((self.bitpos / 8).saturating_sub(self.base)) as usize;
            if used > 65536 {
                self.buf.drain(..used);
                self.base += used as u64;
            }
            let old = self.buf.len();
            self.buf.resize(old + 65536, 0);
            let got = self.inner.read(&mut self.buf[old..])?;
            self.buf.truncate(old + got);
            if got == 0 {
                self.eof = true;
            }
        }
        let mut v: u32 = 0;
        for i in 0..n {
            let p = self.bitpos + i;
            let byte = self.buf[(p / 8 - self.base) as usize];
            v |= (((byte >> (p % 8)) & 1) as u32) << i;
        }
        self.bitpos += n;
        Ok(Some(v))
    }

    fn align(&mut self) {
        let unit = (self.n_bits as u64) << 3;
        // 그룹(n_bits 바이트)은 마지막 정렬 지점부터 센다
        self.bitpos = self.group_start + (self.bitpos - self.group_start).div_ceil(unit) * unit;
        self.group_start = self.bitpos;
    }

    fn step(&mut self) -> io::Result<()> {
        if self.free_ent > self.maxcode {
            self.align();
            self.n_bits += 1;
            self.maxcode = if self.n_bits == self.maxbits { self.maxmaxcode } else { (1 << self.n_bits) - 1 };
        }
        let Some(code) = self.get_code()? else {
            self.done = true;
            return Ok(());
        };
        self.out.clear();
        self.outpos = 0;
        if self.oldcode == -1 {
            if code >= 256 {
                return Err(bad(".Z 데이터가 손상됐어요"));
            }
            self.finchar = code as u8;
            self.oldcode = code as i32;
            self.out.push(code as u8);
            return Ok(());
        }
        if code == 256 && self.block {
            self.free_ent = 256;
            self.align();
            self.n_bits = 9;
            self.maxcode = (1 << 9) - 1;
            return Ok(());
        }
        let incode = code;
        let mut code = code;
        let mut stack: Vec<u8> = Vec::new();
        if code >= self.free_ent {
            if code > self.free_ent {
                return Err(bad(".Z 데이터가 손상됐어요"));
            }
            stack.push(self.finchar);
            code = self.oldcode as u32;
        }
        while code >= 256 {
            if stack.len() > 70000 {
                return Err(bad(".Z 데이터가 손상됐어요"));
            }
            stack.push(self.suffix[code as usize]);
            code = self.prefix[code as usize] as u32;
        }
        self.finchar = code as u8;
        stack.push(self.finchar);
        stack.reverse();
        self.out = stack;
        if self.free_ent < self.maxmaxcode {
            self.prefix[self.free_ent as usize] = self.oldcode as u16;
            self.suffix[self.free_ent as usize] = self.finchar;
            self.free_ent += 1;
        }
        self.oldcode = incode as i32;
        Ok(())
    }
}

impl<R: Read> Read for ZReader<R> {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        let mut n = 0;
        while n < dst.len() {
            if self.outpos < self.out.len() {
                let k = (self.out.len() - self.outpos).min(dst.len() - n);
                dst[n..n + k].copy_from_slice(&self.out[self.outpos..self.outpos + k]);
                self.outpos += k;
                n += k;
                continue;
            }
            if self.done {
                break;
            }
            self.step()?;
        }
        Ok(n)
    }
}

// ------------------------------------------------------------------ lzip / lzma-alone / lz4

/// lzip: 여러 멤버(이어 붙인 .lz)를 차례로 푼다. 멤버 끝의 20바이트 꼬리(CRC·크기)는 건너뛴다.
pub struct LzipReader<R: Read> {
    cur: Option<lzma_rust2::LzmaReader<io::Chain<io::Cursor<Vec<u8>>, R>>>,
    done: bool,
}

fn open_member<R: Read>(mut pending: Vec<u8>, mut src: R, first: bool) -> io::Result<Option<lzma_rust2::LzmaReader<io::Chain<io::Cursor<Vec<u8>>, R>>>> {
    // pending 에서 먼저, 모자라면 src 에서 6바이트 머리를 채운다
    let mut h = [0u8; 6];
    let mut got = 0;
    let take = pending.len().min(6);
    h[..take].copy_from_slice(&pending[..take]);
    got += take;
    pending.drain(..take);
    while got < 6 {
        let n = src.read(&mut h[got..])?;
        if n == 0 {
            break;
        }
        got += n;
    }
    if got < 6 || &h[..4] != b"LZIP" || h[4] > 1 {
        if first {
            return Err(bad("lzip 파일 시작 표시가 아니에요"));
        }
        return Ok(None); // 멤버 뒤 쓰레기/끝
    }
    let b = h[5];
    let mut dict = 1u32 << (b & 0x1f);
    dict -= (dict / 16) * ((b >> 5) as u32 & 7);
    if !(4096..=(1 << 29)).contains(&dict) {
        return Err(bad("lzip 사전 크기가 맞지 않아요"));
    }
    let chain = io::Cursor::new(pending).chain(src);
    // lc=3 lp=0 pb=2 → 속성 바이트 0x5D, 크기는 끝 표시(end marker)로 알림
    let r = lzma_rust2::LzmaReader::new_with_props(chain, u64::MAX, 0x5D, dict, None).map_err(|e| bad(&e.to_string()))?;
    Ok(Some(r))
}

impl<R: Read> Read for LzipReader<R> {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        loop {
            if self.done || dst.is_empty() {
                return Ok(0);
            }
            let Some(r) = self.cur.as_mut() else {
                self.done = true;
                return Ok(0);
            };
            let n = r.read(dst)?;
            if n > 0 {
                return Ok(n);
            }
            // 멤버 끝: 남은 입력을 되찾아 20바이트 꼬리를 건너뛰고 다음 멤버 시도
            let Some(done) = self.cur.take() else { return Ok(0) };
            let (chain, left) = done.into_parts();
            let (cursor, src) = chain.into_inner();
            let mut pending = left;
            let pos = cursor.position() as usize;
            pending.extend_from_slice(&cursor.get_ref()[pos..]);
            let mut src = src;
            let mut skip = 20usize;
            let k = skip.min(pending.len());
            pending.drain(..k);
            skip -= k;
            if skip > 0 {
                let mut tmp = vec![0u8; skip];
                src.read_exact(&mut tmp)?;
            }
            self.cur = open_member(pending, src, false)?;
        }
    }
}

pub fn lzip<'a, R: Read + 'a>(raw: R) -> io::Result<Box<dyn Read + 'a>> {
    let cur = open_member(Vec::new(), raw, true)?;
    Ok(Box::new(LzipReader { cur, done: false }))
}

pub fn lzma_alone<'a, R: BufRead + 'a>(raw: R) -> io::Result<Box<dyn Read + 'a>> {
    let r = lzma_rust2::LzmaReader::new_mem_limit(raw, 512 * 1024, None).map_err(|e| bad(&e.to_string()))?;
    Ok(Box::new(r))
}

pub fn lz4<'a, R: Read + 'a>(raw: R) -> Box<dyn Read + 'a> {
    Box::new(Lz4Read { d: lz4_flex::frame::FrameDecoder::new(Counted { r: raw, n: 0 }) })
}

/// 읽은 바이트 수를 세는 감싸개 (lz4 틀이 끝났는지 파일이 끝났는지 가리려고)
struct Counted<R> {
    r: R,
    n: u64,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let k = self.r.read(buf)?;
        self.n += k as u64;
        Ok(k)
    }
}

/// lz4 읽기: lz4_flex 는 틀 하나가 끝나면 0 을 돌려주므로, 원본이 더 남았으면 다음 틀을 이어 읽는다
/// (`cat a.lz4 b.lz4` 처럼 이어 붙인 파일). '건너뛰는 틀'(skippable frame)에서는 lz4_flex 가 틀 머리 8바이트만
/// 읽고 오류를 내므로, 남은 길이만큼 버리고 이어 읽는다.
struct Lz4Read<R: Read> {
    d: lz4_flex::frame::FrameDecoder<Counted<R>>,
}

impl<R: Read> Read for Lz4Read<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut idle = 0u32;
        loop {
            let before = self.d.get_ref().n;
            match self.d.read(buf) {
                Ok(0) => {
                    // 원본을 하나도 더 못 읽었으면 진짜 끝
                    if self.d.get_ref().n == before {
                        return Ok(0);
                    }
                }
                Ok(k) => return Ok(k),
                Err(e) => {
                    let skip = e.get_ref().and_then(|x| x.downcast_ref::<lz4_flex::frame::Error>()).and_then(|x| match x {
                        lz4_flex::frame::Error::SkippableFrame(n) => Some(*n as u64),
                        _ => None,
                    });
                    let Some(n) = skip else { return Err(e) };
                    let got = std::io::copy(&mut self.d.get_mut().take(n), &mut std::io::sink())?;
                    if got < n {
                        return Err(std::io::ErrorKind::UnexpectedEof.into());
                    }
                }
            }
            idle += 1;
            if idle > 1_000_000 {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "too many empty lz4 frames"));
            }
        }
    }
}

/// 구형 .lzma(LZMA-alone) 머리 모양 검사: 속성 바이트(<225), 사전 크기(2의 거듭제곱 또는 흔한 값), 크기 필드(알 수 없음 또는 합리적)
pub fn looks_like_lzma_alone(m: &[u8]) -> bool {
    if m.len() < 13 || m[0] >= 225 {
        return false;
    }
    let dict = u32::from_le_bytes([m[1], m[2], m[3], m[4]]);
    let size = crate::le::u64(m, 5);
    let dict_ok = dict >= 4096 && (dict.is_power_of_two() || dict.is_multiple_of(1 << 20) || dict.is_multiple_of(1 << 16));
    dict_ok && (size == u64::MAX || size < (1u64 << 48))
}
