# wgpu-hal 30.0.1 — 햄순이zip 고침

원본: crates.io wgpu-hal 30.0.1 (MIT OR Apache-2.0, LICENSE 그대로). 고친 곳은 '햄순이zip 고침' 주석.

1. `src/lib.rs` `HZ_DXGI_FIRST_ONLY` + `src/auxil/dxgi/factory.rs` `enumerate_adapters` (2026-11-25):
   DX12 는 어댑터를 열거할 때 어댑터마다 D3D12 장치를 만들어서, 내장+외장 GPU PC 에서는 두 드라이버가 모두 올라갔다
   (창만 띄워도 개인 메모리 ~450MB). 스위치가 켜져 있으면 DXGI 첫 어댑터(주 화면이 붙은 것)만 연다.
   햄순이zip 은 DX12 첫 시도에서만 켜고, 실패하면 끄고 한 번 더(모든 어댑터) → WARP → OpenGL 순서는 그대로.
   기본(꺼짐)은 원래 동작과 같다.
