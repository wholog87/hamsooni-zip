//! 어느 판인가: 포터블판(GitHub exe)과 스토어판(MSIX)을 가르는 단 하나의 문.
//! - 빌드 때 `store` 기능을 켜면 스토어판이다. 포터블 전용 기능은 코드와 글(언어 표·도움말)에서 아예 빠진다.
//! - 포터블 exe 가 어쩌다 꾸러미 안에서 돌면(`platform::is_packaged`) 런타임에도 스토어처럼 행동한다.

/// 이 exe 가 스토어판으로 빌드되었는가 (컴파일 때 정해짐)
pub const STORE_BUILD: bool = cfg!(feature = "store");

/// 어느 판인지 exe 에 박힌 이름 (`--version` 에 나옴, 꾸러미 만들기가 읽어 확인함)
pub const MARK: &str = if STORE_BUILD { "edition:store" } else { "edition:portable" };

/// 스토어판처럼 행동해야 하는가: 스토어판 빌드이거나 MSIX 꾸러미 안에서 실행 중
pub fn store() -> bool {
    STORE_BUILD || crate::platform::is_packaged()
}

/// 포터블 전용 기능(설치·연결·오른쪽 클릭 메뉴·시작 프로그램·「새 집」·옮긴 exe 안내)을 써도 되는가
pub fn portable() -> bool {
    !store()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_matches_build_feature() {
        assert_eq!(STORE_BUILD, cfg!(feature = "store"));
        // 시험 환경은 꾸러미 안이 아니다
        assert_eq!(store(), STORE_BUILD);
        assert_eq!(portable(), !STORE_BUILD);
    }
}
