//! 鸿蒙专属 FFI 边界。TextureCraft 引擎与全部 UI/绘制逻辑保持在安全 Rust 上游（texturecraft-ui-egui /
//! texturecraft-engine）；本 crate 只做 FFI + 渲染 + 事件泵。
//!
//! 与 gridcraft 的关键差异：GridCraft 的 `SheetApp` 已把宿主缝直接暴露为
//! `new(Session, Services)` / `logic(ctx)` / `ui(ui)`，无需 patch 上游。TextureCraft 的
//! `TextureCraftApp` 是 `impl eframe::App`，与 `eframe::Frame` 绑死。0.7.1 的宿主缝：
//! 构造器 `new(cc: &eframe::CreationContext, session)`，逐帧钩子是 `eframe::App` trait 的
//! `raw_input_hook`/`logic`/`ui`。本适配层用 `_new_kittest` 造空壳 `CreationContext`/`Frame`
//! （句柄皆 `Err(NotSupported)`、window 为 None），以 UFCS 驱动 trait 钩子，不跑 winit 事件
//! 循环；3D GpuLink 经上游 OHOS 门控缝 `host_bind_gpu` 构建（`gpu::init` 是 `pub(crate)`，
//! crate 外不可见）。0.7.4 缝增 `host_replace_files`：文件对话框改为宿主 `Files` 服务架构
//! （`craft::host::Files`），本 crate 的 `files::HmFiles` 桥接 ArkTS picker 替换默认服务。
#![allow(clippy::needless_lifetimes)]
mod appearance;
mod bridge;
mod display_color;
mod file_open;
mod files;
mod form_factor;
mod input;
mod locale;
mod render;

use serde::Deserialize;
use texturecraft_ui_egui::TextureCraftApp;
use std::sync::{mpsc, OnceLock};
use std::time::{Duration, Instant};

/// 把 `log` crate 的记录转到 hilog：wgpu-hal 的 EGL 诊断（平台选择 / surface 创建 / swap 失败）
/// 默认没有 logger 就会被丢掉，设备上完全看不见。
#[cfg(target_env = "ohos")]
mod glog {
    use std::ffi::{CString, c_char};

    unsafe extern "C" {
        fn tc_hilog(level: i32, message: *const c_char);
    }

    struct Hilog;

    impl log::Log for Hilog {
        fn enabled(&self, _: &log::Metadata<'_>) -> bool {
            true
        }

        fn log(&self, record: &log::Record<'_>) {
            let level = match record.level() {
                log::Level::Error => 2,
                log::Level::Warn => 1,
                _ => 0,
            };
            let line = format!("[{}] {}: {}", record.level(), record.target(), record.args());
            if let Ok(text) = CString::new(line) {
                // SAFETY: 有效的 NUL 结尾 C 字符串；tc_hilog 只读该指针。
                unsafe { tc_hilog(level, text.as_ptr()) };
            }
        }

        fn flush(&self) {}
    }

    static LOGGER: Hilog = Hilog;

    pub fn install() {
        if log::set_logger(&LOGGER).is_ok() {
            log::set_max_level(log::LevelFilter::Info);
        }
    }
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct Config {
    files: String,
    #[serde(default)]
    documents: String,
    #[serde(default = "default_scale")]
    scale: f32,
    #[serde(default)]
    language: String,
    /// 系统 locale（`zh-Hans-CN` 这类 BCP-47 标签），决定「跟随系统」解析到哪种语言。
    #[serde(default, rename = "systemLocale")]
    system_locale: String,
    #[serde(default, rename = "displayP3")]
    display_p3: bool,
    #[serde(default, rename = "systemTheme")]
    system_theme: String,
    #[serde(default)]
    fullscreen: bool,
    #[serde(default, rename = "deviceType")]
    device_type: String,
    #[serde(default, rename = "widthVp")]
    width_vp: f32,
}
fn default_scale() -> f32 {
    1.
}

#[allow(dead_code)]
enum Message {
    Attach(usize, u32, u32),
    Resize(u32, u32),
    Detach,
    Frame,
    Active(bool),
    Input(input::Input),
    Open(String, Vec<u8>),
    Drop(String, Vec<u8>, f32, f32),
    DropFile(String, std::fs::File, f32, f32),
    Close,
    Wake(Duration),
    Command(String, serde_json::Value),
}

static SEND: OnceLock<mpsc::Sender<Message>> = OnceLock::new();
fn send(message: Message) {
    if let Some(tx) = SEND.get() {
        let _ = tx.send(message);
    }
}

/// # Safety
/// `ptr`/`len` 必须在调用期间指向可读内存；调用方保证。
unsafe fn bytes<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if len > isize::MAX as usize || (ptr.is_null() && len != 0) {
        return None;
    }
    if len == 0 {
        return Some(&[]);
    }
    Some(unsafe { std::slice::from_raw_parts(ptr, len) })
}

fn copy_bytes(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(data.len())
        .map_err(|e| format!("Not enough memory to open file: {e}"))?;
    bytes.extend_from_slice(data);
    Ok(bytes)
}

fn write_temp_file(dir: &str, name: &str, bytes: &[u8]) -> std::io::Result<String> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let safe: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let path = std::path::Path::new(dir).join(format!("{stamp}_{safe}"));
    std::fs::write(&path, bytes)?;
    Ok(path.to_string_lossy().into_owned())
}

// ===================== FFI 导出（C++ 边界调用） =====================

/// # Safety
/// 指针/长度对必须指向可读内存直到本调用返回；notify 回调在进程生命周期内保持有效。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tc_init(ptr: *const u8, len: usize, notify: bridge::Notify) -> bool {
    let Some(data) = (unsafe { bytes(ptr, len) }) else {
        return false;
    };
    let Ok(config) = serde_json::from_slice::<Config>(data) else {
        return false;
    };
    if !config.scale.is_finite() || config.scale <= 0. || config.scale > 8. {
        return false;
    }
    bridge::init(notify);
    #[cfg(target_env = "ohos")]
    glog::install();
    // 必须在 UI 创建之前：TextureCraft 的「跟随系统」语言经 `i18n::set_language("")` →
    // `sys_locale::get_locale()`（读 LANG 等环境变量）首次求值；先把系统 locale 写进环境变量，
    // 再让 app 读取。
    locale::install(&config.files, &config.system_locale, &config.language);
    if !config.system_theme.is_empty() {
        let dark = config.system_theme.eq_ignore_ascii_case("dark");
        appearance::set_dark(dark);
    }
    let (tx, rx) = mpsc::channel();
    if SEND.set(tx).is_err() {
        return true;
    }
    std::thread::Builder::new()
        .name("texturecraft-native".into())
        .spawn(move || {
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| worker(config, rx)))
                .is_err()
            {
                bridge::notify(0, "error", "Native host initialization failed", &[]);
            }
        })
        .is_ok()
}

/// # Safety
/// 指针/长度对必须可读直到返回。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tc_input(ptr: *const u8, len: usize) {
    let Some(data) = (unsafe { bytes(ptr, len) }) else { return; };
    let Ok(value) = serde_json::from_slice(data) else { return; };
    send(Message::Input(value));
}

/// # Safety
/// 同 `tc_init`。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tc_reply(
    id: u64,
    ok: bool,
    text: *const u8,
    text_len: usize,
    data: *const u8,
    len: usize,
) {
    let Some(text) = (unsafe { bytes(text, text_len) }) else {
        bridge::reply(id, Err("Invalid reply text buffer".into()));
        return;
    };
    let Some(data) = (unsafe { bytes(data, len) }) else {
        bridge::reply(id, Err("Invalid reply data buffer".into()));
        return;
    };
    let text = String::from_utf8_lossy(text).into_owned();
    bridge::reply(
        id,
        if ok {
            copy_bytes(data).map(|data| (text, data))
        } else {
            Err(text)
        },
    );
}

/// # Safety
/// 指针/长度对必须可读直到返回。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tc_open(text: *const u8, n: usize, data: *const u8, len: usize) {
    if let (Some(text), Some(data)) = (unsafe { bytes(text, n) }, unsafe { bytes(data, len) }) {
        match copy_bytes(data) {
            Ok(data) => send(Message::Open(String::from_utf8_lossy(text).into_owned(), data)),
            Err(error) => bridge::notify(0, "error", &error, &[]),
        }
    }
}

/// # Safety
/// 指针/长度对必须可读直到返回。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tc_drop(
    text: *const u8,
    n: usize,
    data: *const u8,
    len: usize,
    x: f32,
    y: f32,
) {
    if !x.is_finite() || !y.is_finite() {
        return;
    }
    if let (Some(text), Some(data)) = (unsafe { bytes(text, n) }, unsafe { bytes(data, len) }) {
        send(Message::Drop(
            String::from_utf8_lossy(text).into_owned(),
            data.to_vec(),
            x,
            y,
        ));
    }
}

/// # Safety
/// `text`/`n` 必须可读且 `fd` 打开直到返回。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tc_drop_file(text: *const u8, n: usize, fd: i32, x: f32, y: f32) {
    if !x.is_finite() || !y.is_finite() {
        return;
    }
    let Some(text) = (unsafe { bytes(text, n) }) else {
        return;
    };
    match unsafe { file_open::duplicate(fd) } {
        Ok(file) => send(Message::DropFile(
            String::from_utf8_lossy(text).into_owned(),
            file,
            x,
            y,
        )),
        Err(error) => bridge::notify(0, "error", &error, &[]),
    }
}

/// # Safety
/// `ptr`/`len` 为自由文本命令标识。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tc_command(ptr: *const u8, len: usize) {
    let Some(data) = (unsafe { bytes(ptr, len) }) else { return; };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(data) else { return; };
    let Some(id) = v.get("id").and_then(|v| v.as_str()) else { return; };
    send(Message::Command(
        id.into(),
        v.get("params").cloned().unwrap_or_default(),
    ));
}

/// # Safety
/// `window` 必须是存活的 OHNativeWindow，且已获取一个原生引用；该引用所有权转移给 worker 及其 wgpu surface。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tc_attach(window: usize, w: u32, h: u32) {
    if window != 0 {
        send(Message::Attach(window, w, h));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn tc_resize(w: u32, h: u32) {
    send(Message::Resize(w, h));
}

#[unsafe(no_mangle)]
pub extern "C" fn tc_detach() {
    bridge::cancel();
    send(Message::Detach);
}

#[unsafe(no_mangle)]
pub extern "C" fn tc_frame() {
    send(Message::Frame);
}

#[unsafe(no_mangle)]
pub extern "C" fn tc_active(active: bool) {
    send(Message::Active(active));
}

#[unsafe(no_mangle)]
pub extern "C" fn tc_close() {
    send(Message::Close);
}

// ===================== 仅 OHOS 宿主逻辑 =====================

#[cfg(target_env = "ohos")]
unsafe extern "C" {
    fn tc_request_vsync();
}

/// 内存版 `eframe::Storage`：首版把 UI 状态 / 模板库的持久化留在内存（鸿蒙沙箱外的文件由 ArkTS
/// 经 picker + fileIo 写盘，故 `save` best-effort、不落盘，不阻断启动）。
#[cfg(target_env = "ohos")]
#[derive(Default)]
struct MemoryStorage(std::collections::HashMap<String, String>);

#[cfg(target_env = "ohos")]
impl eframe::Storage for MemoryStorage {
    fn get_string(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }
    fn set_string(&mut self, key: &str, value: String) {
        self.0.insert(key.to_owned(), value);
    }
    fn remove_string(&mut self, key: &str) {
        self.0.remove(key);
    }
    fn flush(&mut self) {}
}

/// 把 BCP-47 系统语言标签映射到 texturecraft 的界面语言码；映射不到则用系统默认（跟随系统）。
#[cfg(target_env = "ohos")]
fn language_code(tag: &str) -> Option<&'static str> {
    let primary = tag.trim().split(['-', '_']).next().unwrap_or(tag.trim());
    if primary.is_empty() {
        return None;
    }
    Some(match primary {
        "en" => "en",
        "fr" => "fr",
        "de" => "de",
        "es" => "es",
        "pt" => "pt-BR",
        "it" => "it",
        "ja" => "ja",
        "ko" => "ko",
        "ar" => "ar",
        // 简体中文 / 繁体中文 鸿蒙统一用 SC 面，界面走 zh-Hans。
        "zh" => "zh-Hans",
        _ => return None,
    })
}

#[cfg(target_env = "ohos")]
fn worker(config: Config, rx: mpsc::Receiver<Message>) {
    bridge::notify(0, "stage", "Rust worker entered", &[]);
    let ctx = egui::Context::default();
    // 0.7.4 修复（真机触摸回归根因）：上游 0.7.4 把菜单/搜索框/滑块/停靠等全部交互组件改走
    // craft 运行时的 part/press 体系，而该运行时是一个 egui Plugin，必须在首个 pass 之前显式
    // install（crates/ui-egui/src/framework.rs 的 `install`/`install_headless`）。0.7.3 的菜单栏
    // 还是原生 egui `ui.menu_button`、不依赖运行时，所以旧版宿主没装也能用；0.7.4 不装则所有
    // 运行时组件「能画不能点」。OHOS 无 OS 窗口管理，走 headless 缝（NoWindows、Windowing::None，
    // 与宿主未装时 `windowing()` 的默认值一致，不改变文件服务 held 语义）。
    texturecraft_ui_egui::framework::install_headless(&ctx);
    let form = form_factor::Form::new(&config.device_type, config.width_vp);
    bridge::notify(
        0,
        "diagnostic",
        &format!(
            "form factor {:?}, {:.0} vp, {:?}",
            form.device_type, form.width_vp, form.width_class
        ),
        &[],
    );

    // TextureCraft 的 session：起始载入一个内置「材质球」示例工程（等同桌面端 `--control`/
    // `project.sample` 路径），使资产架里的材质球有纹理集可落——空工程态下点击材质球会因
    // `apply_at` 取 `texture_set(0)` 失败而弹「no texture set 0」错误 toast（桌面交互态也是空态，
    // 但移动端资产架常驻可见，故一开机就必然报错）。1024 分辨率对移动端 GLES 内存更友好。
    // 示例工程创建失败时回退到空工程态，不阻断启动。
    let session = match texturecraft_engine::Session::new_project(
        "Untitled",
        texturecraft_engine::geom::primitives::material_ball(),
        "builtin:material_ball",
        None,
        1024,
    ) {
        Ok(session) => session,
        Err(e) => {
            bridge::notify(0, "diagnostic", &format!("sample project failed, using empty session: {e}"), &[]);
            match texturecraft_engine::Session::closed() {
                Ok(session) => session,
                Err(e) => {
                    bridge::notify(0, "error", &format!("session: {e}"), &[]);
                    return;
                }
            }
        }
    };

    // 保存后端：内存 KV（首版）。`new` 用它加载已存 UI 状态（此处为空）。
    let mut storage = MemoryStorage::default();

    // 起始 render_state 为 None：attach 时再绑定 GLES 并经 `host_bind_gpu` 回填。3D 视口在
    // GLES 上由上游 `device_supports_tracing` 优雅降级——v1 不要求 3D 跑通，只要求 2D 主 UI 渲染。
    // 0.7.1 构造器：`TextureCraftApp::new(cc, session)`；`_new_kittest` 给空句柄与 mock
    // integration info，这里只回填 storage 引用。`drop(cc)` 提前结束对 storage 的借用，
    // 后面 `eframe::App::save(&mut app, &mut storage)` 才不冲突。
    let mut cc = eframe::CreationContext::_new_kittest(ctx.clone());
    cc.storage = Some(&storage);
    let mut app = TextureCraftApp::new(&cc, session);
    drop(cc);

    // 文件服务桥接（0.7.4 架构）：上游 `TextureCraftApp::ask_file` 经 `framework_host.files()`
    // 取文件。鸿蒙无原生面板，构造后用一个 `HmFiles`（files.rs）替换宿主默认文件服务：Open/OpenMany
    // 经 `bridge::request("open", …)` 交给 ArkTS 系统 picker（pickDocument 把选中文件复制进沙箱
    // `.inbox` 后回传路径），使「文件 > 打开」等菜单可用。替换经上游 OHOS 缝
    // `TextureCraftApp::host_replace_files`（`Host::with_files` 共享其余全部服务，只递增
    // generation——全仓无人消费 Host 的 generation）。Folder/Save 首版安全降级为取消。
    app.host_replace_files(std::sync::Arc::new(files::HmFiles::default()));

    // 界面语言：默认「跟随系统」（i18n::SYSTEM_LANGUAGE == ""，经 locale::install 写好的 LANG 解析）。
    // 优先用 config.language（ArkTS 的 getSystemLanguage），映射不到则用 config.system_locale
    // （getSystemLocale，如 "zh-Hans-CN"），再退到 sys_locale 读环境变量。
    let mut lang_code: Option<&'static str> = language_code(&config.language);
    if lang_code.is_none() && !config.system_locale.is_empty() {
        lang_code = language_code(&config.system_locale);
    }
    bridge::notify(
        0,
        "diagnostic",
        &format!(
            "lang: systemLang={} systemLocale={} mapped={:?} prefs={}",
            config.language, config.system_locale, lang_code, app.ui.prefs.language
        ),
        &[],
    );
    if let Some(code) = lang_code {
        app.ui.prefs.language = code.to_owned();
        texturecraft_ui_egui::i18n::set_language(&app.ui.prefs.language);
    }
    bridge::notify(
        0,
        "diagnostic",
        &format!("interface language: {}", texturecraft_ui_egui::i18n::current().code),
        &[],
    );

    // 鸿蒙 CJK 字体注入（best-effort）：texturecraft 的 `Script::system_files()` 只扫固定绝对路径，
    // 沙箱写不进，故把系统字体字节经 egui 0.37 的 `Context::add_font` 以 `FontPriority::Lowest` 追加到
    // 所有字体族（只在既有字体缺字形时兜底，不改上游字体定义与主题）。
    //
    // 记录当前已注入的语言：上游 `fonts::update` 在语言切换时用 `set_fonts` 整体替换字体定义，会盖掉
    // 此注入；帧循环在检测到 `prefs.language` 变化后调用 `inject_cjk_fallback` 重新注入（见 Message::Frame）。
    let mut injected_language = app.ui.prefs.language.clone();
    // 0.7.4：`Context::fonts()` 在首个完整 pass 后才有效（`fonts: Option<Fonts>` 由
    // `begin_pass` 内的 `update_fonts_mut` 建好）。注入函数要读字体族清单，故先用一次
    // 空输入探针 pass 提前建好 `Fonts`——此后启动注入经 `add_font` 入队即被
    // `apply_font_changes_now_if_unused` 应用，首个真实帧（下方循环第一次 `editor_frame`）
    // 绘制时 CJK 兜底已就位，与 0.7.3「首帧无缺字」行为一致。探针 pass 无 UI、无文本，
    // 不产生可见画面；其 repaint 记账由后续真实帧的输入覆盖，无副作用。
    let _ = ctx.run_ui(egui::RawInput::default(), |_ui| {});
    inject_cjk_fallback(&ctx, &injected_language);

    bridge::notify(0, "stage", "editor ready", &[]);

    // 起始逻辑帧（无用户输入）：让 app 在宿主登记后先跑一次 logic。与 eframe 原生循环同款：
    // `Frame` 用 `_new_kittest` 空壳（`logic` 钩子不读它）。
    let mut frame = eframe::Frame::_new_kittest();
    let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| eframe::App::logic(&mut app, ctx, &mut frame));

    let mut render = match render::Render::new(config.display_p3) {
        Ok(render) => render,
        Err(error) => {
            bridge::notify(0, "error", &error, &[]);
            return;
        }
    };
    let mut active = true;
    let mut visible = false;
    let mut deadline: Option<Instant> = None;
    let started = Instant::now();
    let mut events: Vec<egui::Event> = Vec::new();
    let mut input_state = input::State::default();
    let mut close = false;
    // 软键盘是否已由宿主弹起：避免每帧重复通知，仅在 egui 文本焦点变化时切换。
    let mut ime_shown = false;

    ctx.set_request_repaint_callback(|info| send(Message::Wake(info.delay)));
    bridge::notify(0, "ready", "Native host initialized", &[]);

    loop {
        let wait = deadline.map(|d| d.saturating_duration_since(Instant::now()));
        let message = match wait {
            Some(wait) => match rx.recv_timeout(wait) {
                Ok(m) => m,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    deadline = None;
                    if active && visible && render.attached() {
                        unsafe { tc_request_vsync() };
                    }
                    continue;
                }
                Err(_) => break,
            },
            None => match rx.recv() {
                Ok(m) => m,
                Err(_) => break,
            },
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || -> Result<(), String> {
                match message {
                    Message::Attach(ptr, w, h) => {
                        visible = w > 0 && h > 0;
                        render.bind(render::Window(ptr), w, h)?;
                        // 绑定 GLES 后把 RenderState 回填给 app，并经上游 OHOS 缝 `host_bind_gpu`
                        // 初始化 3D 的 GpuLink（缝内部同时赋 render_state 与调 gpu::init）。
                        // gpu::init 在 GLES 上可能不可用：包裹 catch_unwind，失败只跳过 3D、不阻断启动。
                        match render.egui_render_state() {
                            Ok(rs) => {
                                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                    app.host_bind_gpu(rs, &ctx)
                                })) {
                                    Ok(Ok(())) => bridge::notify(0, "diagnostic", "3D GpuLink bound on GLES", &[]),
                                    Ok(Err(error)) => bridge::notify(0, "diagnostic", &format!("3D GpuLink init failed on GLES: {error}"), &[]),
                                    Err(_) => bridge::notify(0, "diagnostic", "3D GpuLink init panicked on GLES", &[]),
                                }
                            }
                            Err(error) => bridge::notify(0, "diagnostic", &format!("RenderState construction failed on GLES: {error}"), &[]),
                        }
                        bridge::resume();
                        deadline = Some(Instant::now());
                        // 重连后重置软键盘状态，下一帧按实际焦点重新评估显隐。
                        ime_shown = false;
                        bridge::notify(0, "ready", "Native egui / wgpu GLES", &[]);
                    }
                    Message::Resize(w, h) => {
                        visible = w > 0 && h > 0;
                        render.resize(w, h)?;
                        deadline = Some(Instant::now());
                    }
                    Message::Detach => {
                        visible = false;
                        deadline = None;
                        render.detach();
                        input_state.cancel(&mut events);
                        // 表面销毁时收起软键盘并重置状态，避免重连后状态错乱。
                        ime_shown = false;
                        bridge::notify(0, "ime", "hide", &[]);
                    }
                    Message::Active(value) => {
                        active = value;
                        if active {
                            bridge::resume();
                            deadline = Some(Instant::now());
                        } else {
                            deadline = None;
                            input_state.cancel(&mut events);
                        }
                    }
                    Message::Input(value) => {
                        if value.kind == "system_theme" {
                            let dark = value.text.eq_ignore_ascii_case("dark");
                            appearance::set_dark(dark);
                            deadline = Some(Instant::now());
                            return Ok(());
                        }
                        input_state.push(value, config.scale, &mut events);
                        deadline = Some(Instant::now());
                    }
                    Message::Open(name, data) => {
                        if let Ok(path) = write_temp_file(&config.files, &name, &data) {
                            open_into_app(&mut app, &path);
                        }
                        deadline = Some(Instant::now());
                    }
                    Message::Drop(name, data, _x, _y) => {
                        if let Ok(path) = write_temp_file(&config.files, &name, &data) {
                            open_into_app(&mut app, &path);
                        }
                        deadline = Some(Instant::now());
                    }
                    Message::DropFile(name, file, _x, _y) => {
                        match file_open::read(file) {
                            Ok(data) => {
                                if let Ok(path) = write_temp_file(&config.files, &name, &data) {
                                    open_into_app(&mut app, &path);
                                }
                            }
                            Err(e) => bridge::notify(0, "error", &e, &[]),
                        }
                        deadline = Some(Instant::now());
                    }
                    Message::Close => {
                        bridge::resume();
                        close = true;
                        deadline = Some(Instant::now());
                    }
                    Message::Wake(delay) => {
                        if active && visible {
                            if let Some(next) = Instant::now().checked_add(delay) {
                                deadline = Some(deadline.map_or(next, |d| d.min(next)));
                            }
                        }
                    }
                    Message::Command(id, params) => {
                        let result = app.run(&id, params);
                        bridge::notify(
                            0,
                            "command",
                            &format!("{id}: {result:?}"),
                            &[],
                        );
                        deadline = Some(Instant::now());
                    }
                    Message::Frame => {
                        if !active || !visible {
                            return Ok(());
                        }
                        if !render.attached() {
                            return Ok(());
                        }
                        let size = egui::vec2(
                            render.width as f32 / config.scale,
                            render.height as f32 / config.scale,
                        );
                        let mut raw = egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                            time: Some(started.elapsed().as_secs_f64()),
                            events: std::mem::take(&mut events),
                            system_theme: appearance::current(),
                            ..Default::default()
                        };
                        let viewport = raw.viewports.entry(egui::ViewportId::ROOT).or_default();
                        viewport.native_pixels_per_point = Some(config.scale);
                        viewport.inner_rect = raw.screen_rect;
                        viewport.focused = Some(true);
                        let validating_close = close;
                        if close {
                            viewport.events.push(egui::ViewportEvent::Close);
                            close = false;
                        }
                        // TextureCraft 的宿主缝：logic_host / ui_host（不构造 eframe::Frame）。
                        let output = editor_frame(&ctx, &mut app, raw);
                        // 语言切换时上游 `fonts::update` 用 `set_fonts` 整体替换字体定义，会盖掉
                        // 启动时的 CJK 注入。检测到 `prefs.language` 变化后在 paint 前重新注入，
                        // 使本帧就恢复中文兜底；仅在变化那一刻重读字节，稳态不重复。
                        if app.ui.prefs.language != injected_language {
                            injected_language = app.ui.prefs.language.clone();
                            inject_cjk_fallback(&ctx, &injected_language);
                        }
                        for command in &output.platform_output.commands {
                            if let egui::OutputCommand::OpenUrl(url) = command {
                                bridge::notify(0, "url", &url.url, &[]);
                            }
                        }
                        // 软键盘随文本焦点自动弹起/收起：egui 在有文本字段获得焦点时把
                        // `platform_output.ime` 置为 Some，宿主据此显隐系统输入法键盘。
                        let ime_wanted = output.platform_output.ime.is_some();
                        if ime_wanted != ime_shown {
                            ime_shown = ime_wanted;
                            bridge::notify(0, "ime", if ime_wanted { "show" } else { "hide" }, &[]);
                        }
                        let mut commands = Vec::new();
                        let mut repaint_delay: Option<Duration> = None;
                        if let Some(v) = output.viewport_output.get(&egui::ViewportId::ROOT) {
                            commands.extend(v.commands.clone());
                            repaint_delay = Some(v.repaint_delay);
                        }
                        match close_action(validating_close, &commands) {
                            CloseAction::Confirm => {
                                // 确认关窗：把 UI 状态 best-effort 存进内存存储，再通知宿主销毁。
                                // `save` 是 `eframe::App` 的 trait 方法，宿主侧用全限定 UFCS 调用，
                                // 避免在适配层引入整份 `eframe::App` trait 作用域。
                                eframe::App::save(&mut app, &mut storage);
                                bridge::notify(0, "close", "", &[]);
                            }
                            CloseAction::Request => {
                                close = true;
                                deadline = Some(Instant::now());
                            }
                            CloseAction::Cancel | CloseAction::None => {}
                        }
                        let painted = render.paint(&ctx, output)?;
                        if first_frame_marker(painted) {
                            bridge::notify(0, "first_frame", "Native UI presented", &[]);
                        }
                        // 按 egui 的 `repaint_delay` 排下一帧：视口在动时它是 0（连续重绘），
                        // 静止时是一个很大的值或 MAX（等输入/vsync 唤醒），避免空转耗电。
                        if painted && active && visible && render.attached() {
                            deadline = match repaint_delay {
                                Some(delay) if delay.is_zero() => Some(Instant::now()),
                                Some(delay) if delay < Duration::from_secs(3600) => {
                                    Some(Instant::now() + delay)
                                }
                                _ => None,
                            };
                        }
                    }
                }
                Ok(())
            },
        ));
        let _ = result;
    }
}

#[cfg(target_env = "ohos")]
#[allow(dead_code)]
fn first_frame_marker(painted: bool) -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static FIRST: AtomicBool = AtomicBool::new(false);
    if painted && !FIRST.swap(true, Ordering::AcqRel) {
        true
    } else {
        false
    }
}

#[cfg(target_env = "ohos")]
fn editor_frame(
    ctx: &egui::Context,
    app: &mut TextureCraftApp,
    mut raw: egui::RawInput,
) -> egui::FullOutput {
    // 与 eframe 原生循环（epi_integration.rs）逐帧顺序一致：先 `raw_input_hook`（paint-release /
    // pointer-lock 改写原始输入），再同一 `run_ui` pass 内 `logic` → `ui`。`Frame` 是 `_new_kittest`
    // 空壳：两个钩子只把它当文件对话框/文件面板的父句柄传递，鸿蒙上这两条路分别走 override
    // 与优雅降级，不会读取句柄（皆 `Err(NotSupported)`）。
    eframe::App::raw_input_hook(app, ctx, &mut raw);
    // 0.7.4：craft 字体栈可能在本帧 pass 内用 set_fonts 整体替换字体定义、清掉 CJK 注入；
    // 每帧开头做覆盖率自检、按需补注入（稳态一次 map 查找即早退，零副作用）。
    inject_cjk_fallback(ctx, &app.ui.prefs.language);
    let mut frame = eframe::Frame::_new_kittest();
    let output = ctx.run_ui(raw, |ui| {
        eframe::App::logic(app, ui.ctx(), &mut frame);
        eframe::App::ui(app, ui, &mut frame);
    });
    output
}

/// 注入字体面在 egui `font_data` 里的名字（覆盖率自检的判据）。
#[cfg(target_env = "ohos")]
const CJK_FONT_NAME: &str = "hmos-cjk-han";

/// 把鸿蒙系统 CJK 字体以 `FontPriority::Lowest` 追加到所有字体族（best-effort）。
///
/// **0.7.4 真机教训（2026-12-18，HPR-W72）**：0.7.4 起 craft 字体栈（`UiFonts`/on-demand loader）
/// 会在任意时刻用 `ctx.set_fonts(defs)` **整体替换**字体定义（语言切换、按需加载落地、族清单变化），
/// 把宿主 `add_font` 注入一并清掉；0.7.3「语言不变即稳态、注入不被清」的假设不再成立。真机表现为
/// 全部中文标签渲染为空白（菜单标题、模式标签、货架材质名全「消失」，拉丁字符正常）——不是菜单没画，
/// 是中文标题画成了缺字形的空白。
///
/// 故本函数改为**每帧覆盖率自检、按需补注入**：`font_data` 里仍有 `CJK_FONT_NAME` 即早退（稳态
/// 成本一次 BTreeMap 查找）；被清掉（或启动时族清单尚空）则用缓存字节重新注入。字节按语言泄漏一次
/// 成 `'static`（`FontData::from_static` 克隆只拷 Arc），不再每帧读盘或复制 ~20MB。
///
/// 0.7.4 变更：上游 `theme::font_definitions()` 已删除（字体定义改由 craft 字体栈 `UiFonts`
/// 管理，其 `definitions` 字段是 craft crate 内私有）。字体族清单改从 egui 上下文读回：
/// `Context::fonts()` 在首个完整 pass（`run_ui` → `begin_pass` → `update_fonts_mut`）之后才
/// 有效；启动注入点此前用一次空输入探针 pass 提前建好 `Fonts`（见调用点），故本函数各处调用
/// 都能安全读回族清单。
#[cfg(target_env = "ohos")]
fn inject_cjk_fallback(ctx: &egui::Context, language: &str) {
    // 覆盖率自检：注入面仍在定义里即早退。被 craft 的 set_fonts 整体替换清掉时这里补注入。
    let present = ctx.fonts(|view| view.definitions().font_data.contains_key(CJK_FONT_NAME));
    if present {
        return;
    }
    let Some(bytes) = cjk_bytes_cached(language) else {
        return;
    };
    let families: Vec<egui::FontFamily> = ctx.fonts(|view| view.definitions().families.keys().cloned().collect());
    let count = families.len();
    ctx.add_font(egui::FontInsert {
        name: CJK_FONT_NAME.to_owned(),
        data: egui::FontData::from_static(bytes),
        families: families
            .into_iter()
            .map(|family| egui::InsertFontFamily {
                family,
                priority: egui::FontPriority::Lowest,
            })
            .collect(),
    });
    log::info!("[tc] CJK fallback re-asserted into {count} families for language {language:?}");
}

/// 字体面字节缓存：每语言泄漏一次成 `'static`（~20MB/语言，语言切换罕见），
/// `FontData::from_static` 克隆只拷 Arc，补注入不再读盘或复制字节。
#[cfg(target_env = "ohos")]
fn cjk_bytes_cached(language: &str) -> Option<&'static [u8]> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, &'static [u8]>>> =
        std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let mut cache = cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(bytes) = cache.get(language) {
        return Some(bytes);
    }
    let bytes = locale::cjk_font_bytes(language)?;
    let leaked: &'static [u8] = Box::leak(bytes.into_boxed_slice());
    cache.insert(language.to_owned(), leaked);
    Some(leaked)
}

#[cfg(target_env = "ohos")]
#[derive(Debug, PartialEq, Eq)]
// `None` 为兜底占位（首版 `close_action` 恒返回 Request/Confirm/Cancel），标 `dead_code` 保留语义。
#[allow(dead_code)]
enum CloseAction {
    None,
    Request,
    Cancel,
    Confirm,
}

/// 关窗决策。TextureCraft 没有 gridcraft 的 `allow_close` 标志：未保存改动由上游
/// `windows::close_request` 发 `CancelClose`（并弹出「未保存」对话框）；无改动则确认关。
/// 关窗是**用户/宿主发起**的：只有视口真的带 `Close` 命令（用户按 X）才 Request，
/// 随后 `validating` 帧 Confirm。空闲帧无 close 命令必须返回 `None`——否则每帧都请求关窗，
/// 应用会在第 2 帧自我关闭转后台（真机 2026-11-25 实测：frame=1 Request→frame=2 Confirm→转后台）。
#[cfg(target_env = "ohos")]
fn close_action(validating: bool, commands: &[egui::ViewportCommand]) -> CloseAction {
    if commands.contains(&egui::ViewportCommand::CancelClose) {
        CloseAction::Cancel
    } else if validating {
        CloseAction::Confirm
    } else if commands.contains(&egui::ViewportCommand::Close) {
        CloseAction::Request
    } else {
        CloseAction::None
    }
}

/// 把沙箱文件路径交给上游 `file.open` 命令（在 activity 文档上打开，未改动则替换，否则新开）。
/// 内部经 `app.run` 报错误为 toast，不返回 Result。
#[cfg(target_env = "ohos")]
fn open_into_app(app: &mut TextureCraftApp, path: &str) {
    // texturecraft 的 `file.open` 接 `{path}`；`.tcraft` 工程或网格文件。
    let _ = app.run("file.open", serde_json::json!({ "path": path }));
    log::info!("[tc] open_path: {path}");
}

#[cfg(not(target_env = "ohos"))]
fn worker(_config: Config, _rx: mpsc::Receiver<Message>) {
    bridge::notify(0, "error", "Native host requires an OHOS target", &[]);
}
