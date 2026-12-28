//! 바이트 덩어리에서 리틀 엔디언 숫자 읽기. 범위를 벗어나면 0 (깨진 파일이어도 멈추지 않고, 호출하는 쪽의 검사가 걸러낸다).

fn take<const N: usize>(b: &[u8], o: usize) -> [u8; N] {
    let mut a = [0u8; N];
    if let Some(s) = o.checked_add(N).and_then(|e| b.get(o..e)) {
        a.copy_from_slice(s);
    }
    a
}

pub fn u16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(take(b, o))
}

pub fn u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(take(b, o))
}

pub fn i32(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes(take(b, o))
}

pub fn u64(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(take(b, o))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_stays_quiet_out_of_range() {
        let b = [1u8, 0, 0, 0, 2, 0, 0, 0, 0xff, 0xff, 0xff, 0xff];
        assert_eq!(u32(&b, 0), 1);
        assert_eq!(u16(&b, 4), 2);
        assert_eq!(i32(&b, 8), -1);
        assert_eq!(u64(&b, 0), 0x0000_0002_0000_0001);
        assert_eq!(u32(&b, 10), 0);
        assert_eq!(u32(&b, usize::MAX), 0);
        assert_eq!(u64(&[], 0), 0);
    }
}
