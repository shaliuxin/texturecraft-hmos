#!/usr/bin/env python3
"""Re-apply the OHOS gating patch to third_party/eframe (c81dc560 pristine).

The patch excludes eframe's winit-coupled `native` module on OHOS (the ArkTS+C++ NAPI
host owns the event loop/window/viewport), leaving eframe with types + the App trait.
Regions (11 in lib.rs, 2 in epi.rs) are cfg-gated; placeholders keep always-compiled
type positions (ViewportHooks trait, UserEvent) satisfiable on OHOS.

Usage: python scripts/patch_eframe_ohos.py   (idempotent: skips regions already patched)
Exit: 0 ok; 1 region mismatch (old block not found exactly once).
"""
import sys, os

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
LIB = os.path.join(ROOT, "third_party", "eframe", "src", "lib.rs")
EPI = os.path.join(ROOT, "third_party", "eframe", "src", "epi.rs")

CFG_WASM = '#[cfg(not(target_arch = "wasm32"))]'
CFG_OHOS_GATE = '#[cfg(all(not(target_arch = "wasm32"), not(target_env = "ohos")))]'
CFG_FEAT = '#[cfg(any(feature = "glow", feature = "wgpu_no_default_features"))]'

LIB_REPLACEMENTS = [
    # R1: mod native (+ explanatory comment)
    (CFG_WASM + "\n" + CFG_FEAT + "\nmod native;",
     "// OHOS 补丁：winit 运行时（事件循环/窗口/视口）由 ArkTS+C++ NAPI 侧拥有，\n"
     "// 整个 native 模块在 OHOS 上排除，eframe 只剩类型与 App trait。\n"
     + CFG_OHOS_GATE + "\n" + CFG_FEAT + "\nmod native;"),
    # R2: EframeWinitApplication
    (CFG_WASM + "\n" + CFG_FEAT + "\npub use native::run::EframeWinitApplication;",
     CFG_OHOS_GATE + "\n" + CFG_FEAT + "\npub use native::run::EframeWinitApplication;"),
    # R3: ViewportHooks re-export + OHOS placeholder trait
    # c81dc560 起导出行多了 NativeKeyToken（egui_winit 再导出，OHOS 编译面无引用，整行门控即可）
    (CFG_WASM + "\n" + CFG_FEAT + "\npub use native::viewport_hooks::{NativeKeyToken, ViewportHooks, ViewportWindowKey};",
     "#[cfg(all(\n"
     "    not(target_arch = \"wasm32\"),\n"
     "    not(target_env = \"ohos\"),\n"
     "    any(feature = \"glow\", feature = \"wgpu_no_default_features\")\n"
     "))]\n"
     "pub use native::viewport_hooks::{NativeKeyToken, ViewportHooks, ViewportWindowKey};\n"
     "\n"
     "/// OHOS fallback: the full `ViewportHooks` trait lives in the winit-coupled `native`\n"
     "/// module (excluded on OHOS). `NativeOptions::viewport_hooks` still names it, so an\n"
     "/// empty object-safe trait placeholder keeps the public API compiling on OHOS.\n"
     "#[cfg(target_env = \"ohos\")]\n"
     "pub trait ViewportHooks: Send + Sync {}"),
    # R4: EframePumpStatus
    ('#[cfg(not(any(target_arch = "wasm32", target_os = \"ios\")))]\n' + CFG_FEAT + "\npub use native::run::EframePumpStatus;",
     "#[cfg(all(\n"
     "    not(any(target_arch = \"wasm32\", target_os = \"ios\")),\n"
     "    not(target_env = \"ohos\")\n"
     "))]\n"
     + CFG_FEAT + "\npub use native::run::EframePumpStatus;"),
    # R5: storage_dir
    (CFG_WASM + "\n" + CFG_FEAT + '\n#[cfg(feature = "persistence")]\npub use native::file_storage::storage_dir;',
     CFG_OHOS_GATE + "\n" + CFG_FEAT + '\n#[cfg(feature = "persistence")]\npub use native::file_storage::storage_dir;'),
    # R6: run_native
    (CFG_WASM + "\n" + CFG_FEAT + "\n#[allow(clippy::allow_attributes, clippy::needless_pass_by_value)]\npub fn run_native(",
     CFG_OHOS_GATE + "\n" + CFG_FEAT + "\n#[allow(clippy::allow_attributes, clippy::needless_pass_by_value)]\npub fn run_native("),
    # R7: run_native_ext
    (CFG_WASM + "\n" + CFG_FEAT + "\n#[allow(clippy::allow_attributes, clippy::needless_pass_by_value)]\npub fn run_native_ext(",
     CFG_OHOS_GATE + "\n" + CFG_FEAT + "\n#[allow(clippy::allow_attributes, clippy::needless_pass_by_value)]\npub fn run_native_ext("),
    # R8: create_native
    (CFG_WASM + "\n" + CFG_FEAT + "\npub fn create_native<'a>(",
     CFG_OHOS_GATE + "\n" + CFG_FEAT + "\npub fn create_native<'a>("),
    # R9: init_native
    (CFG_WASM + "\n" + CFG_FEAT + "\nfn init_native(app_name: &str, native_options: &mut NativeOptions) -> Renderer {",
     CFG_OHOS_GATE + "\n" + CFG_FEAT + "\nfn init_native(app_name: &str, native_options: &mut NativeOptions) -> Renderer {"),
    # R10: run_ui_native
    (CFG_WASM + "\n" + CFG_FEAT + "\npub fn run_ui_native(",
     CFG_OHOS_GATE + "\n" + CFG_FEAT + "\npub fn run_ui_native("),
]

EPI_REPLACEMENTS = [
    # R11: UserEvent re-export + OHOS placeholder unit type
    (CFG_WASM + "\n" + CFG_FEAT + "\npub use crate::native::winit_integration::UserEvent;",
     "#[cfg(all(\n"
     "    not(target_arch = \"wasm32\"),\n"
     "    not(target_env = \"ohos\"),\n"
     "    any(feature = \"glow\", feature = \"wgpu_no_default_features\")\n"
     "))]\n"
     "pub use crate::native::winit_integration::UserEvent;\n"
     "\n"
     "/// OHOS fallback: eframe's winit runtime is excluded on OHOS, but `UserEvent` still\n"
     "/// appears in the always-compiled `EventLoopBuilderHook` type alias. A placeholder unit\n"
     "/// type satisfies the type position; the OHOS event loop is owned by the native side.\n"
     "#[cfg(target_env = \"ohos\")]\n"
     "pub type UserEvent = ();"),
]

EXPECTED = {LIB: 11, EPI: 2}  # 'target_env = "ohos"' occurrences after patching


def patch(path, replacements):
    with open(path, encoding="utf-8", newline="") as f:
        text = f.read()
    crlf = "\r\n" in text
    nl = "\r\n" if crlf else "\n"
    applied = skipped = 0
    for old, new in replacements:
        old_n, new_n = old.replace("\n", nl), new.replace("\n", nl)
        if old_n in text:
            n = text.count(old_n)
            if n != 1:
                print(f"FAIL {path}: old block occurs {n}x (expected 1): {old_n[:60]!r}")
                return False
            text = text.replace(old_n, new_n)
            applied += 1
        elif new_n in text:
            skipped += 1  # already patched (idempotent)
        else:
            print(f"FAIL {path}: old block not found: {old_n[:80]!r}")
            return False
    count = text.count('target_env = "ohos"')
    if count != EXPECTED[path]:
        print(f"FAIL {path}: ohos marker count {count} != expected {EXPECTED[path]}")
        return False
    with open(path, "w", encoding="utf-8", newline="") as f:
        f.write(text)
    print(f"OK {os.path.basename(path)}: applied={applied} already={skipped} ohos_markers={count}")
    return True


if __name__ == "__main__":
    ok = patch(LIB, LIB_REPLACEMENTS) and patch(EPI, EPI_REPLACEMENTS)
    sys.exit(0 if ok else 1)