//! RFC 1951 흐름을 훑어 BFINAL 위치를 찾고, 완전한 libdeflate raw 조각들을
//! 하나의 표준 Deflate 흐름으로 잇는다.
//!
//! libdeflate 1.26 에는 사전·sync flush 가 없어 pigz 식 32KiB 점화는 못 쓴다.
//! 대신 조각마다 완전한 흐름을 만든 뒤, 마지막이 아닌 흐름의 BFINAL 만 지우고
//! 비트 단위로 이어 붙인다. (바이트 단위로만 이으면 마지막 바이트의 남은 비트가 깨진다.)
//!
//! 비트는 바이트 안에서 LSB 가 먼저, 허프만 부호는 그 비트로 MSB 부터 복원한다.

use std::fmt;

#[derive(Debug)]
pub struct WalkError(pub String);

impl fmt::Display for WalkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for WalkError {}

type Res<T> = Result<T, WalkError>;

fn err(s: impl Into<String>) -> WalkError {
    WalkError(s.into())
}

struct BitReader<'a> {
    data: &'a [u8],
    /// Next byte to pull.
    pos: usize,
    bitbuf: u64,
    nbits: u32,
    /// Total bits consumed from the start of `data`.
    consumed: u64,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0, bitbuf: 0, nbits: 0, consumed: 0 }
    }

    fn get_bits(&mut self, n: u32) -> Res<u32> {
        if n == 0 {
            return Ok(0);
        }
        if n > 32 {
            return Err(err("get_bits n>32"));
        }
        while self.nbits < n {
            if self.pos >= self.data.len() {
                return Err(err(format!(
                    "truncated: need {n} bits at bit {}, pos {}",
                    self.consumed, self.pos
                )));
            }
            self.bitbuf |= (self.data[self.pos] as u64) << self.nbits;
            self.pos += 1;
            self.nbits += 8;
        }
        let v = (self.bitbuf & ((1u64 << n) - 1)) as u32;
        self.bitbuf >>= n;
        self.nbits -= n;
        self.consumed += n as u64;
        Ok(v)
    }

    fn align_byte(&mut self) {
        let rem = self.consumed % 8;
        if rem != 0 {
            // Discard leftover bits of the current byte. They are already in
            // bitbuf (nbits should equal 8-rem).
            let drop = 8 - rem as u32;
            let _ = self.get_bits(drop);
        }
    }
}

struct Huff {
    /// maps[len][code] = symbol, or 0xFFFF if unused. code is the canonical
    /// integer whose MSB is the first Huffman bit.
    maps: Vec<Vec<u16>>,
}

impl Huff {
    fn from_lengths(lengths: &[u8]) -> Res<Self> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            if l > 15 {
                return Err(err(format!("code length {l} > 15")));
            }
            if l > 0 {
                counts[l as usize] += 1;
            }
        }
        // RFC 1951: all-zero lengths would leave no symbols; allowed only for
        // an unused alphabet (we still build an empty table).
        let mut next_code = [0u32; 16];
        let mut code = 0u32;
        for bits in 1..=15 {
            code = (code + counts[bits - 1] as u32) << 1;
            next_code[bits] = code;
        }
        let mut maps: Vec<Vec<u16>> = (0..16).map(|len| {
            if len == 0 {
                Vec::new()
            } else {
                vec![0xFFFFu16; 1usize << len]
            }
        }).collect();
        for (sym, &l) in lengths.iter().enumerate() {
            if l == 0 {
                continue;
            }
            let c = next_code[l as usize];
            let max = 1u32 << l;
            if c >= max {
                return Err(err(format!("canonical code overflow len={l} code={c} sym={sym}")));
            }
            maps[l as usize][c as usize] = sym as u16;
            next_code[l as usize] = c + 1;
        }
        Ok(Self { maps })
    }

    fn decode(&self, br: &mut BitReader<'_>) -> Res<u16> {
        let mut code = 0u32;
        for len in 1..=15 {
            let bit = br.get_bits(1)?;
            code = (code << 1) | bit;
            let sym = self.maps[len][code as usize];
            if sym != 0xFFFF {
                return Ok(sym);
            }
        }
        Err(err("invalid Huffman code"))
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
    131, 163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 32] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577, 0, 0,
];
const DIST_EXTRA: [u8; 32] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13, 0, 0,
];
const CLEN_ORDER: [u8; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

fn fixed_lit() -> Huff {
    let mut l = vec![0u8; 288];
    for i in 0..144 {
        l[i] = 8;
    }
    for i in 144..256 {
        l[i] = 9;
    }
    for i in 256..280 {
        l[i] = 7;
    }
    for i in 280..288 {
        l[i] = 8;
    }
    Huff::from_lengths(&l).expect("fixed lit")
}

fn fixed_dist() -> Huff {
    Huff::from_lengths(&[5u8; 32]).expect("fixed dist")
}

fn skip_litlen_stream(br: &mut BitReader<'_>, lit: &Huff, dist: &Huff) -> Res<()> {
    loop {
        let sym = lit.decode(br)?;
        if sym < 256 {
            continue;
        }
        if sym == 256 {
            return Ok(());
        }
        if sym > 285 {
            return Err(err(format!("bad length symbol {sym}")));
        }
        let li = (sym - 257) as usize;
        let _len = LEN_BASE[li] as u32 + br.get_bits(LEN_EXTRA[li] as u32)?;
        let ds = dist.decode(br)? as usize;
        if ds > 29 {
            return Err(err(format!("bad distance symbol {ds}")));
        }
        let _d = DIST_BASE[ds] as u32 + br.get_bits(DIST_EXTRA[ds] as u32)?;
    }
}

fn read_dyn_tables(br: &mut BitReader<'_>) -> Res<(Huff, Huff)> {
    let hlit = br.get_bits(5)? as usize + 257;
    let hdist = br.get_bits(5)? as usize + 1;
    let hclen = br.get_bits(4)? as usize + 4;
    if hlit > 286 || hdist > 32 || hclen > 19 {
        return Err(err(format!("bad dyn header hlit={hlit} hdist={hdist} hclen={hclen}")));
    }
    let mut clen = [0u8; 19];
    for i in 0..hclen {
        clen[CLEN_ORDER[i] as usize] = br.get_bits(3)? as u8;
    }
    let clen_h = Huff::from_lengths(&clen)?;
    let need = hlit + hdist;
    let mut lens = vec![0u8; need];
    let mut i = 0usize;
    let mut prev = 0u8;
    while i < need {
        let s = clen_h.decode(br)?;
        match s {
            0..=15 => {
                lens[i] = s as u8;
                prev = s as u8;
                i += 1;
            }
            16 => {
                if i == 0 {
                    return Err(err("code 16 with no previous length"));
                }
                let n = 3 + br.get_bits(2)? as usize;
                if i + n > need {
                    return Err(err("code 16 overrun"));
                }
                for _ in 0..n {
                    lens[i] = prev;
                    i += 1;
                }
            }
            17 => {
                let n = 3 + br.get_bits(3)? as usize;
                if i + n > need {
                    return Err(err("code 17 overrun"));
                }
                prev = 0;
                i += n;
            }
            18 => {
                let n = 11 + br.get_bits(7)? as usize;
                if i + n > need {
                    return Err(err("code 18 overrun"));
                }
                prev = 0;
                i += n;
            }
            _ => return Err(err(format!("bad clen symbol {s}"))),
        }
    }
    let lit = Huff::from_lengths(&lens[..hlit])?;
    let dist = Huff::from_lengths(&lens[hlit..])?;
    Ok((lit, dist))
}

/// Result of walking a complete raw DEFLATE stream.
pub struct StreamInfo {
    /// Bit index of the BFINAL flag of the last block (the one with BFINAL=1).
    pub bfinal_bit: u64,
    /// Exact number of bits in the stream (after the last EOB / stored payload).
    pub bit_len: u64,
    /// Number of blocks.
    #[allow(dead_code)]
    pub nblocks: usize,
}

/// Walk one complete raw stream. Stops at the first block with BFINAL=1.
pub fn walk_stream(data: &[u8]) -> Res<StreamInfo> {
    let mut br = BitReader::new(data);
    let mut nblocks = 0usize;
    let mut bfinal_bit = 0u64;
    loop {
        let start = br.consumed;
        let bfinal = br.get_bits(1)?;
        let btype = br.get_bits(2)?;
        nblocks += 1;
        if bfinal == 1 {
            bfinal_bit = start;
        }
        match btype {
            0 => {
                br.align_byte();
                // LEN and NLEN are little-endian 16-bit, byte aligned.
                let len = br.get_bits(16)?;
                let nlen = br.get_bits(16)?;
                if len != (!nlen & 0xffff) {
                    return Err(err(format!("stored LEN/NLEN mismatch len={len} nlen={nlen}")));
                }
                for _ in 0..len {
                    let _ = br.get_bits(8)?;
                }
            }
            1 => {
                let lit = fixed_lit();
                let dist = fixed_dist();
                skip_litlen_stream(&mut br, &lit, &dist)?;
            }
            2 => {
                let (lit, dist) = read_dyn_tables(&mut br)?;
                skip_litlen_stream(&mut br, &lit, &dist)?;
            }
            _ => return Err(err("reserved BTYPE 3")),
        }
        if bfinal == 1 {
            break;
        }
    }
    Ok(StreamInfo { bfinal_bit, bit_len: br.consumed, nblocks })
}

/// Clear the BFINAL bit of the last block, in place. Returns stream info.
pub fn clear_bfinal(data: &mut [u8]) -> Res<StreamInfo> {
    let info = walk_stream(data)?;
    let i = (info.bfinal_bit / 8) as usize;
    let b = (info.bfinal_bit % 8) as u8;
    if i >= data.len() {
        return Err(err("bfinal bit past end"));
    }
    data[i] &= !((1u8) << b);
    Ok(info)
}

/// Append `bit_len` bits of `src` (LSB-first) onto a pending bit writer.
pub struct BitPacker {
    pub out: Vec<u8>,
    bitbuf: u64,
    nbits: u32,
}

impl BitPacker {
    pub fn new() -> Self {
        Self { out: Vec::new(), bitbuf: 0, nbits: 0 }
    }

    pub fn write_bits(&mut self, val: u64, n: u32) {
        if n == 0 {
            return;
        }
        self.bitbuf |= val << self.nbits;
        self.nbits += n;
        while self.nbits >= 8 {
            self.out.push(self.bitbuf as u8);
            self.bitbuf >>= 8;
            self.nbits -= 8;
        }
    }

    pub fn append_stream_bits(&mut self, src: &[u8], bit_len: u64) -> Res<()> {
        let need = bit_len.div_ceil(8);
        if need as usize > src.len() {
            return Err(err(format!("bit_len {bit_len} exceeds src {}", src.len())));
        }
        let full = (bit_len / 8) as usize;
        for &b in &src[..full] {
            self.write_bits(b as u64, 8);
        }
        let rem = (bit_len % 8) as u32;
        if rem > 0 {
            let mask = (1u64 << rem) - 1;
            self.write_bits((src[full] as u64) & mask, rem);
        }
        Ok(())
    }

    /// 빈 저장 블록으로 바이트 경계를 맞춘다 (다음 조각의 저장 블록 정렬이 혼자일 때와 같아짐)
    pub fn sync_flush(&mut self) {
        self.write_bits(0, 3);
        let pad = (8 - self.nbits % 8) % 8;
        self.write_bits(0, pad);
        self.write_bits(0xFFFF_0000, 32);
    }

    /// Flush leftover bits into a final byte (high bits zero).
    pub fn finish(mut self) -> Vec<u8> {
        if self.nbits > 0 {
            self.out.push(self.bitbuf as u8);
        }
        self.out
    }
}

/// Join complete raw libdeflate streams: clear BFINAL on all but the last,
/// then tightly pack bits. The last stream keeps its BFINAL=1.
pub fn join_streams(streams: &[Vec<u8>]) -> Res<Vec<u8>> {
    if streams.is_empty() {
        return Err(err("no streams to join"));
    }
    let mut pack = BitPacker::new();
    let last = streams.len() - 1;
    for (i, s) in streams.iter().enumerate() {
        let mut buf = s.clone();
        let info = if i == last {
            walk_stream(&buf)?
        } else {
            clear_bfinal(&mut buf)?
        };
        pack.append_stream_bits(&buf, info.bit_len)?;
        if i != last {
            pack.sync_flush();
        }
    }
    Ok(pack.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_small_walk() {
        // These tests run only if libdeflater is linked from integration;
        // unit tests here just check Huff construction.
        let h = fixed_lit();
        assert_eq!(h.maps[7].iter().filter(|&&s| s != 0xFFFF).count(), 24);
    }
}
