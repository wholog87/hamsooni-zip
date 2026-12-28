//! 실행 파일에 넣은 제3자 라이선스 고지. 사용자가 저장을 고를 때만 파일로 쓴다.

/// `tools/gen-notices.py` 가 만든 고지 전문 (윈도우 실행 파일 기준).
pub const TEXT: &str = include_str!("../THIRD-PARTY-NOTICES.txt");

#[cfg(test)]
mod tests {
    // 라이선스 검사에서 나온 구멍이 다시 생기지 않게
    #[test]
    fn notices_cover_both_targets_and_known_gaps() {
        let t = super::TEXT;
        for must in ["windows_aarch64_gnullvm", "windows_x86_64_gnu", "Hz/hz_rng.h", "Hz/hz7.cpp", "Nunito", "SIL Open Font License", "GNU LESSER GENERAL PUBLIC LICENSE", "unRAR", "aarch64-pc-windows-gnullvm", "Modified by the Hamsooni Zip project", "깃허브 릴리스마다 함께 공개하며,", "주소는 https://github.com/wholog87/hamsooni-zip/releases 입니다.", "빌드 방법은 README 의 「빌드」 항목을 보세요.", "UnRAR 7.23", "요청하시면", "libdeflate", "Eric Biggers"] {
            assert!(t.contains(must), "고지에 {must} 가 없어요 — python3 tools/gen-notices.py");
        }
        assert!(!t.starts_with(' '), "고지 머리말이 들여쓰기된 채로 나옴 (dedent 깨짐)");
        for gone in ["배포 예정", "HANDOVER.md", "RESTORE.txt"] {
            assert!(!t.contains(gone), "고지에 공개본에 없는 {gone} 가 남아 있어요 — python3 tools/gen-notices.py");
        }
    }

    #[test]
    fn notices_rustc_version_is_current() {
        let Ok(out) = std::process::Command::new("rustc").arg("--version").output() else { return };
        let v = String::from_utf8_lossy(&out.stdout).split_whitespace().nth(1).unwrap_or("").to_string();
        if v.is_empty() {
            return;
        }
        assert!(super::TEXT.contains(&format!("rustc {v},")), "고지의 rustc 판이 지금({v})과 달라요 — python3 tools/gen-notices.py");
    }
}
