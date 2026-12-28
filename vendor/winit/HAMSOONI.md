# winit 0.30.13 — 햄순이zip 고침

원본: crates.io winit 0.30.13 (Apache-2.0, LICENSE 그대로). 고친 곳은 '햄순이zip 고침' 주석.

1. `src/platform_impl/windows/monitor.rs` `MonitorHandle::name`·`native_identifier`·`size` (2026-11-28):
   `GetMonitorInfoW` 가 실패하면 `unwrap()` 으로 패닉했다. 모니터를 뽑거나, 절전에서 깨어나거나, 원격 데스크톱이
   붙고 떨어지는 순간 핸들이 사라지면 실패할 수 있다. egui-winit 은 매 프레임 `current_monitor().size()` 를 부르므로
   그 순간 화면 스레드가 패닉해 프로그램이 끝났다(같은 꼴의 신고: rust-windowing/winit#3102, #3258).
   이제 `name` 은 None, `native_identifier` 는 빈 문자열, `size` 는 0x0 을 돌려준다.
   egui-winit·eframe 은 크기 0 을 '모름'으로 다룬다(가운데 놓기·가장 큰 모니터 계산에서 0 을 건너뜀).

winit 을 올릴 때: 새 판에도 같은 unwrap 이 있는지 보고 이 고침을 옮기거나, 고쳐졌으면 이 폴더와 [patch] 줄을 지운다.
`diag::tests::winit_monitor_patch_is_in_use` 가 판이 어긋나면 알려 준다.
