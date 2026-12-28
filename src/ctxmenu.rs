//! 탐색기 오른쪽 클릭 메뉴로 들어온 실행(`--ctx <동작> <경로>`)의 인자 해석과, 여러 파일 선택 시 하나로 모으기.
//!

//! 탐색기는 여러 파일을 고르고 메뉴를 누르면 파일마다 프로그램을 따로 실행한다. 그래서 가장 먼저 뜬 실행(대표)이
//! 잠깐(마지막 조각이 온 뒤 0.7초) 기다리며 나머지 실행들이 우편함(mailslot, 메모리 속 이름 있는 통로)으로 보낸 경로를 모은다.
//! 파일·레지스트리·상주 프로세스 없음. 나머지 실행은 경로를 넘기고 바로 종료한다.

use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Compress,
    QuickZip,
    ExtractHere,
    ExtractFolder,
    ExtractTo,
    Test,
    Open,
    TidyFind,
}

impl Verb {
    pub fn parse(s: &str) -> Option<Verb> {
        Some(match s {
            "compress" => Verb::Compress,
            "quickzip" => Verb::QuickZip,
            "extract-here" => Verb::ExtractHere,
            "extract-folder" => Verb::ExtractFolder,
            "extract-to" => Verb::ExtractTo,
            "test" => Verb::Test,
            "open" => Verb::Open,
            "tidy-find" => Verb::TidyFind,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Verb::Compress => "compress",
            Verb::QuickZip => "quickzip",
            Verb::ExtractHere => "extract-here",
            Verb::ExtractFolder => "extract-folder",
            Verb::ExtractTo => "extract-to",
            Verb::Test => "test",
            Verb::Open => "open",
            Verb::TidyFind => "tidy-find",
        }
    }
    /// 여러 파일을 한 번에 모아야 하는 동작인가 (열기는 파일마다 창을 따로 연다)
    pub fn aggregates(self) -> bool {
        !matches!(self, Verb::Open)
    }
}

/// `--ctx <동작> <경로…>` 이면 (동작, 경로들)
pub fn parse_args(args: &[OsString]) -> Option<(Verb, Vec<PathBuf>)> {
    if args.first().and_then(|a| a.to_str()) != Some("--ctx") {
        return None;
    }
    let verb = Verb::parse(args.get(1)?.to_str()?)?;
    Some((verb, args[2..].iter().map(PathBuf::from).collect()))
}

/// 대표 실행이면 모은 경로 전체를, 나머지 실행이면 None(경로는 대표에게 넘겼으니 그냥 끝내면 됨)
pub fn gather(verb: Verb, mine: Vec<PathBuf>) -> Option<Vec<PathBuf>> {
    if !verb.aggregates() || mine.is_empty() {
        return Some(mine);
    }
    #[cfg(windows)]
    {
        win::gather(verb, mine)
    }
    #[cfg(not(windows))]
    {
        Some(mine)
    }
}

#[cfg(windows)]
mod win {
    use super::Verb;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, GENERIC_WRITE, ERROR_ALREADY_EXISTS, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, FILE_SHARE_READ, OPEN_EXISTING};
    use windows_sys::Win32::System::Mailslots::{CreateMailslotW, GetMailslotInfo};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn user_tag() -> String {
        std::env::var("USERNAME").unwrap_or_default().chars().filter(|c| c.is_ascii_alphanumeric()).collect()
    }

    pub fn gather(verb: Verb, mine: Vec<PathBuf>) -> Option<Vec<PathBuf>> {
        let tag = format!("HamsooniZip.ctx.{}.{}", verb.name(), user_tag());
        let mutex_name = w(&format!("Local\\{tag}"));
        let slot_name = format!("\\\\.\\mailslot\\{tag}");
        unsafe {
            let m = CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr());
            if m.is_null() {
                return Some(mine);
            }
            let follower = GetLastError() == ERROR_ALREADY_EXISTS;
            if follower {
                // 대표의 우편함이 열릴 때까지 잠깐 재시도하며 내 경로를 보낸다
                let wn = w(&slot_name);
                for _ in 0..60 {
                    let h = CreateFileW(wn.as_ptr(), GENERIC_WRITE, FILE_SHARE_READ, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut());
                    if h != INVALID_HANDLE_VALUE {
                        let mut ok = true;
                        for p in &mine {
                            let u: Vec<u16> = p.as_os_str().encode_wide().collect();
                            let mut wrote = 0u32;
                            ok &= WriteFile(h, u.as_ptr() as *const u8, (u.len() * 2) as u32, &mut wrote, std::ptr::null_mut()) != 0;
                        }
                        CloseHandle(h);
                        if ok {
                            return None;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                return Some(mine); // 대표가 없다/못 보냄 → 혼자 처리
            }
            // 대표: 우편함을 열고 조각이 더 안 올 때까지 모은다
            let wn = w(&slot_name);
            let slot = CreateMailslotW(wn.as_ptr(), 0, 0, std::ptr::null());
            if slot == INVALID_HANDLE_VALUE {
                return Some(mine);
            }
            let mut all = mine;
            let start = Instant::now();
            let mut last = Instant::now();
            loop {
                let (mut next, mut count) = (0u32, 0u32);
                if GetMailslotInfo(slot, std::ptr::null_mut(), &mut next, &mut count, std::ptr::null_mut()) == 0 {
                    break;
                }
                if count > 0 && next != 0xFFFF_FFFF {
                    let mut buf = vec![0u8; next as usize];
                    let mut got = 0u32;
                    if ReadFile(slot, buf.as_mut_ptr(), next, &mut got, std::ptr::null_mut()) != 0 {
                        let u: Vec<u16> = buf[..got as usize].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                        all.push(PathBuf::from(String::from_utf16_lossy(&u)));
                        last = Instant::now();
                    }
                    continue;
                }
                if last.elapsed() > Duration::from_millis(700) || start.elapsed() > Duration::from_secs(8) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            CloseHandle(slot);
            // 뮤텍스는 프로세스가 끝날 때까지 들고 있음(늦게 온 실행은 대표가 없다고 보고 혼자 처리)
            let _keep = m;
            all.sort();
            all.dedup();
            Some(all)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse() {
        for v in [Verb::Compress, Verb::QuickZip, Verb::ExtractHere, Verb::ExtractFolder, Verb::ExtractTo, Verb::Test, Verb::Open, Verb::TidyFind] {
            assert_eq!(Verb::parse(v.name()), Some(v));
        }
        let a: Vec<OsString> = ["--ctx", "tidy-find", r"D:\사진"].iter().map(Into::into).collect();
        let (v, p) = parse_args(&a).unwrap();
        assert_eq!(v, Verb::TidyFind);
        assert_eq!(p, vec![PathBuf::from(r"D:\사진")]);
        let a: Vec<OsString> = ["--ctx", "extract-folder", "a.zip", "b b.zip"].iter().map(Into::into).collect();
        let (v, p) = parse_args(&a).unwrap();
        assert_eq!(v, Verb::ExtractFolder);
        assert_eq!(p, vec![PathBuf::from("a.zip"), PathBuf::from("b b.zip")]);
        assert!(parse_args(&["x".into()]).is_none());
        assert!(parse_args(&["--ctx".into(), "bogus".into()]).is_none());
    }
}
