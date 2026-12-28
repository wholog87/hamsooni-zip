//! 7Z 실행 파일 필터: PE/ELF 기계 종류로 BCJ 를 고른다. 같은 파일이면 언제나 같은 선택.
use sevenz_rust2::{EncoderConfiguration, EncoderMethod};
use std::io::Read;
use std::path::Path;

/// 솔리드 폴더를 나눌 때 쓰는 필터 순서 (결정적)
pub const FILTER_ORDER: &[EncoderMethod] = &[
    EncoderMethod::BCJ_X86_FILTER,
    EncoderMethod::BCJ_ARM64_FILTER,
    EncoderMethod::BCJ_ARM_FILTER,
    EncoderMethod::BCJ_ARM_THUMB_FILTER,
    EncoderMethod::BCJ_PPC_FILTER,
    EncoderMethod::BCJ_SPARC_FILTER,
    EncoderMethod::BCJ_IA64_FILTER,
    EncoderMethod::BCJ_RISCV_FILTER,
];

/// 라이브러리는 vec 앞이 파일에 가까운 쪽이라, 필터는 맨 뒤에 둔다 ([LZMA2, BCJ], 암호가 있으면 [AES, LZMA2, BCJ]).
pub fn with_filter(mut methods: Vec<EncoderConfiguration>, filter: EncoderMethod) -> Vec<EncoderConfiguration> {
    methods.push(filter.into());
    methods
}

/// 파일 앞부분을 보고 쓸 BCJ 를 고른다. 읽기에 실패하거나 실행 파일이 아니면 없음.
pub fn sevenz_bcj_filter(path: &Path) -> Option<EncoderMethod> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = [0u8; 4096];
    let n = f.read(&mut buf).ok()?;
    filter_from_header(&buf[..n])
}

pub fn filter_from_header(data: &[u8]) -> Option<EncoderMethod> {
    if let Some(m) = pe_filter(data) {
        return Some(m);
    }
    elf_filter(data)
}

fn u16_at(data: &[u8], off: usize, be: bool) -> Option<u16> {
    let b = data.get(off..off + 2)?;
    Some(if be { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) })
}

fn u32_le(data: &[u8], off: usize) -> Option<u32> {
    let b = data.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn pe_filter(data: &[u8]) -> Option<EncoderMethod> {
    if data.len() < 64 || data[0] != b'M' || data[1] != b'Z' {
        return None;
    }
    let lfanew = u32_le(data, 0x3C)? as usize;
    if lfanew.checked_add(6)? > data.len() {
        return None;
    }
    if data[lfanew..lfanew + 4] != *b"PE\0\0" {
        return None;
    }
    pe_machine_known(u16_at(data, lfanew + 4, false)?)
}

fn pe_machine_known(machine: u16) -> Option<EncoderMethod> {
    // IMAGE_FILE_MACHINE_*
    match machine {
        0x014C | 0x8664 => Some(EncoderMethod::BCJ_X86_FILTER), // I386, AMD64
        0xAA64 => Some(EncoderMethod::BCJ_ARM64_FILTER),
        0x01C0 => Some(EncoderMethod::BCJ_ARM_FILTER),
        0x01C2 | 0x01C4 => Some(EncoderMethod::BCJ_ARM_THUMB_FILTER), // THUMB, ARMNT
        0x01F0 | 0x01F1 => Some(EncoderMethod::BCJ_PPC_FILTER),
        0x0200 => Some(EncoderMethod::BCJ_IA64_FILTER),
        0x5032 | 0x5064 | 0x5128 => Some(EncoderMethod::BCJ_RISCV_FILTER),
        _ => None,
    }
}
fn elf_filter(data: &[u8]) -> Option<EncoderMethod> {
    if data.len() < 20 || data[..4] != *b"\x7fELF" {
        return None;
    }
    let be = match data[5] {
        1 => false,
        2 => true,
        _ => return None,
    };
    elf_machine(u16_at(data, 18, be)?)
}

fn elf_machine(machine: u16) -> Option<EncoderMethod> {
    match machine {
        3 | 6 | 62 => Some(EncoderMethod::BCJ_X86_FILTER), // 386, 486, X86_64
        183 => Some(EncoderMethod::BCJ_ARM64_FILTER),      // AARCH64
        40 => Some(EncoderMethod::BCJ_ARM_FILTER),
        20 | 21 => Some(EncoderMethod::BCJ_PPC_FILTER), // PPC, PPC64
        2 | 18 | 43 => Some(EncoderMethod::BCJ_SPARC_FILTER),
        50 => Some(EncoderMethod::BCJ_IA64_FILTER),
        243 => Some(EncoderMethod::BCJ_RISCV_FILTER),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pe(machine: u16, lfanew: usize) -> Vec<u8> {
        let mut d = vec![0u8; lfanew + 8];
        d[0] = b'M';
        d[1] = b'Z';
        d[0x3C..0x40].copy_from_slice(&(lfanew as u32).to_le_bytes());
        d[lfanew..lfanew + 4].copy_from_slice(b"PE\0\0");
        d[lfanew + 4..lfanew + 6].copy_from_slice(&machine.to_le_bytes());
        d
    }

    fn elf(machine: u16, be: bool) -> Vec<u8> {
        let mut d = vec![0u8; 24];
        d[..4].copy_from_slice(b"\x7fELF");
        d[4] = 2;
        d[5] = if be { 2 } else { 1 };
        let b = if be { machine.to_be_bytes() } else { machine.to_le_bytes() };
        d[18..20].copy_from_slice(&b);
        d
    }

    #[test]
    fn pe_and_elf_machine_pick_bcj() {
        assert_eq!(filter_from_header(&pe(0x014C, 0x80)), Some(EncoderMethod::BCJ_X86_FILTER));
        assert_eq!(filter_from_header(&pe(0x8664, 0x80)), Some(EncoderMethod::BCJ_X86_FILTER));
        assert_eq!(filter_from_header(&pe(0xAA64, 0x80)), Some(EncoderMethod::BCJ_ARM64_FILTER));
        assert_eq!(filter_from_header(&pe(0x01C0, 0x80)), Some(EncoderMethod::BCJ_ARM_FILTER));
        assert_eq!(filter_from_header(&pe(0x01C4, 0x80)), Some(EncoderMethod::BCJ_ARM_THUMB_FILTER));
        assert_eq!(filter_from_header(&elf(62, false)), Some(EncoderMethod::BCJ_X86_FILTER));
        assert_eq!(filter_from_header(&elf(183, false)), Some(EncoderMethod::BCJ_ARM64_FILTER));
        assert_eq!(filter_from_header(&elf(40, true)), Some(EncoderMethod::BCJ_ARM_FILTER));
        assert_eq!(filter_from_header(&elf(243, false)), Some(EncoderMethod::BCJ_RISCV_FILTER));
        assert_eq!(filter_from_header(b"not an image"), None);
        assert_eq!(filter_from_header(&pe(0x0000, 0x80)), None);
        // MZ only, no PE
        let mut mz = vec![0u8; 64];
        mz[0] = b'M';
        mz[1] = b'Z';
        mz[0x3C] = 0x40;
        assert_eq!(filter_from_header(&mz), None);
    }

    #[test]
    fn filter_appends_last_for_encode_order() {
        let base = vec![EncoderMethod::LZMA2.into()];
        let v = with_filter(base, EncoderMethod::BCJ_X86_FILTER);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].method, EncoderMethod::LZMA2);
        assert_eq!(v[1].method, EncoderMethod::BCJ_X86_FILTER);
    }
}
