//! 위치를 옮겨도 버퍼를 버리지 않는 읽기 (ZIP 항목 풀기용)
//!
//! zip 라이브러리는 항목마다 머리 → 내용 → 머리 확인 → 원래 자리로 여러 번 위치를 옮긴다.
//! 표준 버퍼 읽기는 옮길 때마다 버퍼를 버리고 다시 채워서, 작은 파일 5만 개짜리 42MB ZIP 을 풀 때
//! 디스크에서 2GB 를 읽었음. 옮긴 자리가 이미 버퍼 안이면 버퍼 안에서 자리만 바꾼다. 결과 바이트는 같다.

use std::io::{self, Read, Seek, SeekFrom, Write};

pub struct SeekBuf<R> {
    inner: R,
    buf: Box<[u8]>,
    /// buf[0] 의 파일 안 위치. 안쪽 읽기의 현재 위치는 언제나 start + filled.
    start: u64,
    pos: usize,
    filled: usize,
}

impl<R: Read + Seek> SeekBuf<R> {
    pub fn with_capacity(cap: usize, mut inner: R) -> io::Result<Self> {
        let start = inner.stream_position()?;
        Ok(Self { inner, buf: vec![0u8; cap.max(1)].into_boxed_slice(), start, pos: 0, filled: 0 })
    }

    fn here(&self) -> u64 {
        self.start + self.pos as u64
    }

    fn drop_buf_at(&mut self, at: u64) {
        self.start = at;
        self.pos = 0;
        self.filled = 0;
    }
}

impl<R: Read + Seek> Read for SeekBuf<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.pos == self.filled {
            let at = self.start + self.filled as u64;
            if out.len() >= self.buf.len() {
                // 큰 읽기는 버퍼를 거치지 않음
                let n = self.inner.read(out)?;
                self.drop_buf_at(at + n as u64);
                return Ok(n);
            }
            let n = self.inner.read(&mut self.buf)?;
            self.start = at;
            self.pos = 0;
            self.filled = n;
            if n == 0 {
                return Ok(0);
            }
        }
        let n = (self.filled - self.pos).min(out.len());
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

impl<R: Read + Seek> Seek for SeekBuf<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(n) => n,
            SeekFrom::Current(d) => self.here().checked_add_signed(d).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before start"))?,
            SeekFrom::End(_) => {
                let at = self.inner.seek(to)?;
                self.drop_buf_at(at);
                return Ok(at);
            }
        };
        if target >= self.start && target <= self.start + self.filled as u64 {
            self.pos = (target - self.start) as usize;
            return Ok(target);
        }
        let at = self.inner.seek(SeekFrom::Start(target))?;
        self.drop_buf_at(at);
        Ok(at)
    }

    fn stream_position(&mut self) -> io::Result<u64> {
        Ok(self.here())
    }
}

/// ZIP 을 쓸 때 쓰는 버퍼 크기 (머리를 고쳐 쓰러 돌아올 때 아직 버퍼 안에 있도록 작은 파일 몇 백 개 분량)
pub const ZIP_WRITE_BUF: usize = 256 * 1024;

/// 위치를 옮겨도 버퍼를 비우지 않는 쓰기 (ZIP 만들기·고치기용)
///
/// zip 라이브러리는 항목마다 지금 위치를 묻고(`stream_position`), 머리를 쓴 뒤 내용이 끝나면 머리로 돌아가
/// 크기·검사값을 고쳐 쓰고 다시 끝으로 돌아온다. 표준 `BufWriter` 는 위치를 옮기거나 물을 때마다 버퍼를
/// 비워서, 작은 파일 10만 개면 쓰기 20만 번·위치 이동 20만~50만 번이 됐다. 옮긴 자리가 아직 버퍼 안이면
/// 버퍼 안에서 고치거나 자리만 바꾼다. 다 쓴 파일의 바이트는 표준 버퍼로 쓸 때와 같다.
pub struct SeekWriteBuf<W: Write + Seek> {
    inner: W,
    buf: Vec<u8>,
    cap: usize,
    /// buf[0] 의 파일 안 위치. 안쪽의 현재 위치는 언제나 start + buf.len().
    start: u64,
    /// 버퍼 안 현재 위치 (논리 위치 = start + pos)
    pos: usize,
}

impl<W: Write + Seek> SeekWriteBuf<W> {
    pub fn with_capacity(cap: usize, mut inner: W) -> io::Result<Self> {
        let start = inner.stream_position()?;
        Ok(Self { inner, buf: Vec::with_capacity(cap.max(1)), cap: cap.max(1), start, pos: 0 })
    }

    fn here(&self) -> u64 {
        self.start + self.pos as u64
    }

    /// 버퍼를 안쪽에 쓰고 비운다. 끝나면 안쪽 위치 = 논리 위치 = start
    fn flush_buf(&mut self) -> io::Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        self.inner.write_all(&self.buf)?;
        let end = self.start + self.buf.len() as u64;
        let at = self.here();
        if at != end {
            self.inner.seek(SeekFrom::Start(at))?;
        }
        self.start = at;
        self.buf.clear();
        self.pos = 0;
        Ok(())
    }
}

impl<W: Write + Seek> Write for SeekWriteBuf<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let total = data.len();
        let mut data = data;
        // 버퍼 안을 덮어쓰는 부분
        if self.pos < self.buf.len() {
            let n = (self.buf.len() - self.pos).min(data.len());
            self.buf[self.pos..self.pos + n].copy_from_slice(&data[..n]);
            self.pos += n;
            data = &data[n..];
        }
        if data.is_empty() {
            return Ok(total);
        }
        // 여기서부터는 버퍼 끝에 덧붙임 (pos == buf.len())
        if self.buf.len() + data.len() > self.cap {
            self.flush_buf()?;
            if data.len() >= self.cap {
                self.inner.write_all(data)?;
                self.start += data.len() as u64;
                return Ok(total);
            }
        }
        self.buf.extend_from_slice(data);
        self.pos = self.buf.len();
        Ok(total)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flush_buf()?;
        self.inner.flush()
    }
}

impl<W: Write + Seek> Seek for SeekWriteBuf<W> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(n) => n,
            SeekFrom::Current(d) => self.here().checked_add_signed(d).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before start"))?,
            SeekFrom::End(_) => {
                self.flush_buf()?;
                let at = self.inner.seek(to)?;
                self.start = at;
                return Ok(at);
            }
        };
        if target >= self.start && target <= self.start + self.buf.len() as u64 {
            self.pos = (target - self.start) as usize;
            return Ok(target);
        }
        self.flush_buf()?;
        let at = self.inner.seek(SeekFrom::Start(target))?;
        self.start = at;
        Ok(at)
    }

    fn stream_position(&mut self) -> io::Result<u64> {
        Ok(self.here())
    }
}

impl<W: Write + Seek> Drop for SeekWriteBuf<W> {
    fn drop(&mut self) {
        // 표준 BufWriter 처럼 버려질 때 남은 것을 쓴다 (오류는 호출한 쪽이 flush 로 확인)
        let _ = self.flush_buf();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufReader, Cursor, Write};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    /// 안쪽에서 실제로 읽은 바이트 수를 세는 읽기
    struct Counting<R> {
        inner: R,
        read: Arc<AtomicU64>,
    }
    impl<R: Read> Read for Counting<R> {
        fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
            let n = self.inner.read(b)?;
            self.read.fetch_add(n as u64, Ordering::Relaxed);
            Ok(n)
        }
    }
    impl<R: Seek> Seek for Counting<R> {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.inner.seek(to)
        }
    }

    fn small_zip(n: usize) -> Vec<u8> {
        let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for i in 0..n {
            zw.start_file(format!("d{}/f{i}.txt", i % 37), opt).unwrap();
            let body: String = (0..(50 + i % 900)).map(|k| char::from(b'a' + ((i * 7 + k * 13) % 26) as u8)).collect();
            zw.write_all(body.as_bytes()).unwrap();
        }
        zw.finish().unwrap().into_inner()
    }

    fn extract_all<R: Read + Seek>(r: R) -> Vec<Vec<u8>> {
        let mut za = zip::ZipArchive::new(r).unwrap();
        (0..za.len())
            .map(|i| {
                let mut v = Vec::new();
                za.by_index(i).unwrap().read_to_end(&mut v).unwrap();
                v
            })
            .collect()
    }

    // 작은 파일이 많은 ZIP 을 풀 때 읽은 양이 ZIP 크기의 몇 배로 늘지 않아야 함 (예전엔 ~48배)
    #[test]
    fn zip_extract_reads_about_archive_size_not_many_times_more() {
        let z = small_zip(3000);
        let len = z.len() as u64;
        let new_read = Arc::new(AtomicU64::new(0));
        let got = extract_all(SeekBuf::with_capacity(crate::open::ZIP_READ_BUF, Counting { inner: Cursor::new(z.clone()), read: new_read.clone() }).unwrap());
        let old_read = Arc::new(AtomicU64::new(0));
        let want = extract_all(BufReader::new(Counting { inner: Cursor::new(z), read: old_read.clone() }));
        assert_eq!(got, want, "같은 내용");
        let (n, o) = (new_read.load(Ordering::Relaxed), old_read.load(Ordering::Relaxed));
        eprintln!("ZIP {len} B, SeekBuf {n} B, BufReader {o} B");
        assert!(n <= len * 2, "읽은 양 {n} B, ZIP {len} B (표준 버퍼 {o} B)");
        assert!(o > n * 4, "비교용: 표준 버퍼는 훨씬 많이 읽음 ({o} vs {n})");
    }

    #[test]
    fn seeks_inside_and_outside_buffer_match_plain_cursor() {
        let data: Vec<u8> = (0..200_000u32).map(|i| (i * 31 % 251) as u8).collect();
        let mut a = SeekBuf::with_capacity(4096, Cursor::new(data.clone())).unwrap();
        let mut b = Cursor::new(data);
        let steps: [(SeekFrom, usize); 9] = [
            (SeekFrom::Start(10), 100),
            (SeekFrom::Current(-50), 30),
            (SeekFrom::Current(5000), 9000),
            (SeekFrom::Start(9000), 1),
            (SeekFrom::End(-10), 100),
            (SeekFrom::Start(4095), 2),
            (SeekFrom::Current(0), 4096),
            (SeekFrom::Start(199_999), 5),
            (SeekFrom::Start(300_000), 5),
        ];
        for (to, len) in steps {
            assert_eq!(a.seek(to).unwrap(), b.seek(to).unwrap());
            let (mut x, mut y) = (vec![0u8; len], vec![0u8; len]);
            let (nx, ny) = (a.read(&mut x).unwrap(), b.read(&mut y).unwrap());
            // 버퍼 끝에서 짧게 읽힐 수 있으니 read_exact 로 맞춤
            let mut x2 = x[..nx].to_vec();
            if nx < ny {
                let mut rest = vec![0u8; ny - nx];
                a.read_exact(&mut rest).unwrap();
                x2.extend(rest);
            }
            assert_eq!(&x2[..], &y[..ny]);
            if nx > ny {
                panic!("더 많이 읽음");
            }
            assert_eq!(a.stream_position().unwrap(), b.stream_position().unwrap());
        }
        assert!(a.seek(SeekFrom::Current(-10_000_000)).is_err());
    }
    /// 쓰기·위치 이동·위치 묻기·비우기를 무작위로 섞어도 버퍼 없이 쓴 것(Cursor)과 위치 값·결과 바이트가 같음
    #[test]
    fn write_buffer_matches_plain_cursor_on_random_operations() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for cap in [1usize, 7, 64, 1000] {
            let mut a = SeekWriteBuf::with_capacity(cap, Cursor::new(Vec::new())).unwrap();
            let mut b = Cursor::new(Vec::new());
            for step in 0..4000 {
                match next() % 8 {
                    0..=3 => {
                        let n = (next() % 150) as usize + usize::from(next() % 50 == 0) * 3000;
                        let d: Vec<u8> = (0..n).map(|_| next() as u8).collect();
                        a.write_all(&d).unwrap();
                        b.write_all(&d).unwrap();
                    }
                    4 => {
                        let to = SeekFrom::Start(next() % (b.get_ref().len() as u64 + 40));
                        assert_eq!(a.seek(to).unwrap(), b.seek(to).unwrap(), "cap {cap} step {step}");
                    }
                    5 => {
                        let cur = b.position() as i64;
                        let d = (next() % 300) as i64 - 150;
                        let to = SeekFrom::Current(d.max(-cur));
                        assert_eq!(a.seek(to).unwrap(), b.seek(to).unwrap(), "cap {cap} step {step}");
                    }
                    6 => {
                        if next() % 4 == 0 {
                            assert_eq!(a.seek(SeekFrom::End(0)).unwrap(), b.seek(SeekFrom::End(0)).unwrap());
                        } else {
                            a.flush().unwrap();
                        }
                    }
                    _ => assert_eq!(a.stream_position().unwrap(), b.stream_position().unwrap(), "cap {cap} step {step}"),
                }
            }
            a.flush().unwrap();
            assert_eq!(a.stream_position().unwrap(), b.stream_position().unwrap());
            assert_eq!(a.inner.get_ref(), b.get_ref(), "cap {cap}: 결과 바이트");
        }
    }

    /// 안쪽에서 실제로 일어난 쓰기·위치 이동 횟수를 세는 쓰기
    struct CountW {
        inner: Cursor<Vec<u8>>,
        writes: Arc<AtomicU64>,
        seeks: Arc<AtomicU64>,
    }
    impl Write for CountW {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.writes.fetch_add(1, Ordering::Relaxed);
            self.inner.write(b)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.inner.flush()
        }
    }
    impl Seek for CountW {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.seeks.fetch_add(1, Ordering::Relaxed);
            self.inner.seek(to)
        }
    }

    // 작은 파일이 많은 ZIP 을 만들 때: 결과는 표준 버퍼와 같은 바이트, 안쪽 쓰기·위치 이동은 훨씬 적음
    #[test]
    fn zip_write_syscalls_drop_and_bytes_stay_the_same() {
        fn build<W: Write + Seek>(w: W, n: usize) -> W {
            let mut zw = zip::ZipWriter::new(w);
            let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).last_modified_time(zip::DateTime::default());
            for i in 0..n {
                zw.start_file(format!("d{}/f{i}.txt", i % 37), opt).unwrap();
                let body: String = (0..(50 + i % 900)).map(|k| char::from(b'a' + ((i * 7 + k * 13) % 26) as u8)).collect();
                zw.write_all(body.as_bytes()).unwrap();
            }
            zw.finish().unwrap()
        }
        let n = 3000;
        let (w1, s1) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
        let std_out = build(io::BufWriter::new(CountW { inner: Cursor::new(Vec::new()), writes: w1.clone(), seeks: s1.clone() }), n);
        let std_bytes = std_out.into_inner().map_err(|e| e.into_error()).unwrap().inner.into_inner();
        let (w2, s2) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
        let mut new_out = build(SeekWriteBuf::with_capacity(256 * 1024, CountW { inner: Cursor::new(Vec::new()), writes: w2.clone(), seeks: s2.clone() }).unwrap(), n);
        new_out.flush().unwrap();
        let new_bytes = new_out.inner.inner.get_ref().clone();
        assert_eq!(new_bytes, std_bytes, "만든 ZIP 바이트가 같아야 함");
        let (sw, ss, nw, ns) = (w1.load(Ordering::Relaxed), s1.load(Ordering::Relaxed), w2.load(Ordering::Relaxed), s2.load(Ordering::Relaxed));
        eprintln!("BufWriter: 쓰기 {sw} 이동 {ss} / SeekWriteBuf: 쓰기 {nw} 이동 {ns}");
        assert!(nw * 20 < sw && ns * 20 < ss, "표준 버퍼 {sw}/{ss} → {nw}/{ns}");
        // 만든 ZIP 이 읽히고 항목 수가 맞음
        assert_eq!(zip::ZipArchive::new(Cursor::new(new_bytes)).unwrap().len(), n);
    }

}
