# Modified copy

This is `gpui_renderer_d3d11` 0.3.0 (Apache-2.0, see LICENSE-APACHE), from https://github.com/zed-industries/gpui.

Changed for OxyVibe: in `src/directx_renderer.rs`, the interface is drawn on the topmost layer of the window. The other layer holds the wallpaper: see `crates/app/src/wallpaper.rs`.
