//! OHOS type-only stub for `winit`.
//!
//! The real `winit` crate refuses to compile for `aarch64-unknown-linux-ohos`
//! (`compile_error!("The platform you're compiling for is not supported by winit")`),
//! because it needs a platform backend. HarmonyOS drives the window/event loop and
//! rendering from the native (ArkTS + C++ NAPI) side, so the Rust adapter only needs
//! the *types* that eframe's always-compiled, winit-free code references — no runtime
//! window/event-loop machinery.
//!
//! This stub provides exactly that type surface. Methods that would touch a real
//! backend panic at runtime (they must never be called on OHOS, since the native
//! side owns the loop). It is wired in via the adapter's `[patch.crates-io]` for the
//! OHOS target only; non-OHOS targets keep using the real winit fork.

/// Error types re-exported by eframe's `Error` enum.
pub mod error {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct OsError(pub String);

    impl std::fmt::Display for OsError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(&self.0)
        }
    }
    impl std::error::Error for OsError {}

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct EventLoopError(pub String);

    impl std::fmt::Display for EventLoopError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(&self.0)
        }
    }
    impl std::error::Error for EventLoopError {}

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct NotSupportedError(pub String);

    impl std::fmt::Display for NotSupportedError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(&self.0)
        }
    }
    impl std::error::Error for NotSupportedError {}
}

/// Event-loop types referenced by eframe's public API.
pub mod event_loop {
    use std::marker::PhantomData;

    /// Placeholder; the OHOS event loop is owned by the native side.
    #[derive(Clone, Default)]
    pub struct EventLoopBuilder<T> {
        _p: PhantomData<T>,
    }

    #[derive(Default)]
    pub struct EventLoop<T> {
        _p: PhantomData<T>,
    }

    pub struct EventLoopProxy<T> {
        _p: PhantomData<T>,
    }
}

/// Window types referenced by eframe's `CreationContext` / `Frame`.
pub mod window {
    /// Opaque placeholder for a winit window. eframe only ever stores it behind an
    /// `Option<Arc<Window>>` and checks `is_none()`; the native side owns the real
    /// window. No methods are exercised on OHOS.
    #[derive(Clone, Default)]
    pub struct Window;

    #[cfg(feature = "rwh_06")]
    impl raw_window_handle::HasWindowHandle for Window {
        fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
            // OHOS: the native side owns the real window; this stub is never used for actual rendering.
            // Return a dangling handle that will never be dereferenced on OHOS.
            unsafe {
                Ok(raw_window_handle::WindowHandle::borrow_raw(
                    raw_window_handle::RawWindowHandle::OhosNdk(
                        raw_window_handle::OhosNdkWindowHandle::new(std::ptr::NonNull::dangling())
                    )
                ))
            }
        }
    }

    #[cfg(feature = "rwh_06")]
    impl raw_window_handle::HasDisplayHandle for Window {
        fn display_handle(&self) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
            // OHOS: display handle is managed by the native side.
            Ok(raw_window_handle::DisplayHandle::ohos())
        }
    }

    impl Window {
        /// Return the inner size of the window. On OHOS, this is managed by the native side.
        pub fn inner_size(&self) -> super::dpi::PhysicalSize<u32> {
            // OHOS: the native side owns the window; this stub returns a placeholder size.
            super::dpi::PhysicalSize::new(0, 0)
        }

        /// Return the physical cursor position. On OHOS, this is managed by the native side.
        pub fn cursor_position(&self) -> Option<super::dpi::PhysicalPosition<f64>> {
            None
        }

        /// Notify the window system that we're about to present a frame.
        /// On OHOS, this is managed by the native side and is a no-op.
        pub fn pre_present_notify(&self) {
            // OHOS: no-op, the native side handles presentation.
        }

        /// Set window visibility. eframe fork rev c455004 的 egui-wgpu 在 GPU 设备丢失
        /// （device-lost 泄漏 surface）时会调用它隐藏对应窗口；OHOS 上窗口显隐由宿主
        /// （XComponent/Ability）管理，此处为 no-op。
        pub fn set_visible(&self, _visible: bool) {
            // OHOS: no-op, the host manages window visibility.
        }

        /// Query window visibility. Returns `None` to mean "unsupported" — mirrors the
        /// winit semantic used by egui-wgpu (`is_visible().is_none()` → try minimize).
        /// OHOS 上可见性由宿主管理，stub 不跟踪，恒返回 `None`。
        pub fn is_visible(&self) -> Option<bool> {
            None
        }

        /// Minimize the window. egui-wgpu device-lost 路径在 `is_visible()` 返回 `None`
        /// 时调用；OHOS 上窗口状态由宿主管理，此处为 no-op。
        pub fn set_minimized(&self, _minimized: bool) {
            // OHOS: no-op, the host manages window state.
        }
    }

    #[derive(Clone, Default)]
    pub struct WindowAttributes;

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Theme;

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WindowId;
}

/// Platform-specific re-exports eframe references in its public options.
pub mod platform {
    pub mod android {
        pub mod activity {
            /// Opaque placeholder mirroring `android_activity::AndroidApp`. eframe stores
            /// it as `Option<AndroidApp>` in `NativeOptions`; never constructed on OHOS.
            #[derive(Clone)]
            pub struct AndroidApp;
        }
    }

    pub mod startup_notify {
        /// Trait mirror of `winit::platform::startup_notify::WindowExtStartupNotify`.
        /// Only referenced (behind a wayland/x11 cfg that the OHOS build does not take).
        pub trait WindowExtStartupNotify {
            fn request_activation_token(&self) -> Result<(), super::super::error::NotSupportedError> {
                unimplemented!("winit startup_notify is not available on OHOS")
            }
        }
    }
}

/// DPI and physical size types referenced by egui-wgpu's winit integration.
pub mod dpi {
    /// Physical size in physical pixels. Fields are public to match winit's API.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct PhysicalSize<T: 'static> {
        pub width: T,
        pub height: T,
    }

    impl<T: Clone + Copy + Default + PartialEq + Eq + std::fmt::Debug + 'static> PhysicalSize<T> {
        pub fn new(width: T, height: T) -> Self {
            Self { width, height }
        }

        pub fn width(&self) -> T {
            self.width
        }

        pub fn height(&self) -> T {
            self.height
        }
    }

    /// Logical size in logical pixels.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct LogicalSize<T: 'static> {
        width: T,
        height: T,
    }

    impl<T: Clone + Copy + Default + PartialEq + Eq + std::fmt::Debug + 'static> LogicalSize<T> {
        pub fn new(width: T, height: T) -> Self {
            Self { width, height }
        }

        pub fn width(&self) -> T {
            self.width
        }

        pub fn height(&self) -> T {
            self.height
        }
    }

    /// Physical position in physical pixels.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct PhysicalPosition<T: 'static> {
        x: T,
        y: T,
    }

    impl<T: Clone + Copy + Default + PartialEq + Eq + std::fmt::Debug + 'static> PhysicalPosition<T> {
        pub fn new(x: T, y: T) -> Self {
            Self { x, y }
        }

        pub fn x(&self) -> T {
            self.x
        }

        pub fn y(&self) -> T {
            self.y
        }
    }
}

/// Re-export of raw-window-handle types when rwh_06 feature is enabled.
#[cfg(feature = "rwh_06")]
pub mod raw_window_handle {
    pub use raw_window_handle::*;
}
