//! OHOS type-only stub for `egui-winit` — compiles to nothing.
//!
//! The real `egui-winit` translates winit events into egui input, manages the
//! OS clipboard/IME, and processes viewport commands — all of which require a
//! winit backend that does not exist for `aarch64-unknown-linux-ohos`. On OHOS
//! the native side owns the event loop and rendering (via egui-wgpu).
//!
//! The adapter's eframe copy (third_party/eframe, restored into the cargo git
//! cache by scripts/restore_eframe.sh) gates its entire winit-coupled `native`
//! module off with `#[cfg(not(target_env = "ohos"))]`, so once eframe is
//! patched no compiled code references any `egui_winit` symbol. The only thing
//! this stub must still provide is the crate identity plus the feature names
//! eframe's feature graph resolves against (`persistence` pulls
//! `egui-winit/serde`; the rest are no-ops kept for parity).
//!
//! It is wired in via the adapter's `[patch."https://github.com/storytold/egui.git"]`
//! section for the OHOS target only; non-OHOS targets keep using the real crate.