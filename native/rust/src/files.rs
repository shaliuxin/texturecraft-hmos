//! 鸿蒙 `Files` 服务实现：把 0.7.4 的 `craft::host::Files` 文件服务桥接到 ArkTS 系统 picker。
//!
//! 0.7.4 起上游文件对话框改为宿主服务架构：`TextureCraftApp::ask_file` 经
//! `framework_host.files().pick(request)` 取 `PickId`，应答稍后经 `take_answer` 收取。
//! 桌面端由 craft-dialogs 弹原生面板；鸿蒙无原生面板，本实现经 `bridge::request("open", …)`
//! 把请求交给 ArkTS（`pickDocument` 把选中文件复制进沙箱 `.inbox` 后回传路径），同步阻塞
//! 等待回包后把 `Picked` 入队——与 0.7.3 的 `Dialogs::set_override` 通路同一机制（真机已验证），
//! 但不再需要假窗口句柄（`DialogWindow`）与 `drain_override` 排空。
//!
//! 语义平权 0.7.3：`Open`/`OpenMany` 经系统 picker 取路径；`Folder`/`Save` 首版未接线其
//! 字节/目录通路，安全降级为 `Cancelled`（功能不崩，功能缺口在升级文档披露）。
//! `read`/`write`/`exists` 走 `std::fs`（与 craft 的 `NoPickFiles` 同语义：write 为原子
//! tmp+rename）。`can_pick()` 为 `true`：picker 回传的是沙箱内真实路径，`read()` 可重开。
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use craft::host::{FileError, Files, PickId, PickKind, PickRequest, Picked};

/// 中毒互斥锁恢复：与 bridge.rs 一致，锁中毒时不 panic，直接接管数据。
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// `std::io::Error` → `FileError`，带上路径（craft 内部的 `with_path` 是私有的，这里自映射）。
fn map_io_error(e: std::io::Error, path: &Path) -> FileError {
    match e.kind() {
        std::io::ErrorKind::NotFound => FileError::NotFound(path.to_path_buf()),
        std::io::ErrorKind::PermissionDenied => FileError::PermissionDenied(path.to_path_buf()),
        _ => FileError::Other(e.to_string()),
    }
}

#[derive(Default)]
pub struct HmFiles {
    /// 已发出的票号，从 1 起（与 bridge.rs 的 NEXT 同风格）。
    next: Mutex<u64>,
    /// 已应答的票，FIFO；`take_answer` 按票号查找移除。
    answered: Mutex<VecDeque<(PickId, Picked)>>,
    /// 每个 purpose 上次应答选中的文件夹（`last_folder` 查询用；ArkTS picker 自身不跨会话记忆）。
    last_folder: Mutex<HashMap<String, PathBuf>>,
}

impl HmFiles {
    /// 记录 `purpose` 上次选中的文件夹（取选中路径的父目录），供后续同 purpose 请求参考。
    fn remember_folder(&self, request: &PickRequest, path: &Path) {
        if let Some(parent) = path.parent() {
            lock(&self.last_folder).insert(request.purpose.clone(), parent.to_path_buf());
        }
    }
}

impl Files for HmFiles {
    fn pick(&self, request: PickRequest) -> PickId {
        let id = {
            let mut next = lock(&self.next);
            *next += 1;
            PickId(*next)
        };
        let picked = match request.kind {
            PickKind::Open | PickKind::OpenMany => {
                // 桥接 ArkTS 系统 picker：ArkTS 把选中文件复制进沙箱 .inbox 后经 bridge::reply 回传路径。
                // 同步阻塞至回包（与 0.7.3 override 通路同：帧线程阻塞等 ArkTS 主线程 picker，真机已验证）。
                let title = request.title.clone().unwrap_or_default();
                log::info!("[tc] files: open requested (title={title:?}, many={})", matches!(request.kind, PickKind::OpenMany));
                match crate::bridge::request("open", &title, &[]) {
                    Ok((path, _bytes)) => {
                        log::info!("[tc] files: open replied: path={path}");
                        let chosen = PathBuf::from(path);
                        self.remember_folder(&request, &chosen);
                        Picked::Paths(vec![chosen])
                    }
                    Err(why) => {
                        log::info!("[tc] files: open cancelled/failed: {why}");
                        Picked::Cancelled
                    }
                }
            }
            // Folder/Save 首版未接线其字节/目录通路（0.7.3 平权），安全降级为取消。
            PickKind::Folder | PickKind::Save => {
                log::info!("[tc] files: {:?} kind not wired in v1, answering Cancelled", request.kind);
                Picked::Cancelled
            }
        };
        lock(&self.answered).push_back((id, picked));
        id
    }

    fn take_answer(&self, id: PickId) -> Option<Picked> {
        let mut answered = lock(&self.answered);
        let at = answered.iter().position(|(pid, _)| *pid == id)?;
        // 注意：本工具链（rustc 1.99）的 `VecDeque::remove` 返回 `Option<T>`（越界安全），
        // 与 `Vec::remove`（直接返回 T）不同。
        answered.remove(at).map(|(_, picked)| picked)
    }

    fn forget(&self, id: PickId) {
        lock(&self.answered).retain(|(pid, _)| *pid != id);
    }

    /// 恒 `None`：`pick()` 同步阻塞至 ArkTS 回包后才返回，不存在「在屏」的未应答票。
    fn pending_pick(&self) -> Option<craft::host::PendingPick> {
        None
    }

    fn read(&self, path: &Path) -> Result<Vec<u8>, FileError> {
        std::fs::read(path).map_err(|e| map_io_error(e, path))
    }

    /// 原子写（tmp+rename），与 craft 的 `NoPickFiles` 同语义；无宿主页面，恒 `Ok(false)`。
    fn write(&self, path: &Path, bytes: &[u8], _intent: craft::host::WriteIntent) -> Result<bool, FileError> {
        let tmp = path.with_extension(format!("{}.tmp", path.extension().and_then(|e| e.to_str()).unwrap_or("")));
        std::fs::write(&tmp, bytes).map_err(|e| map_io_error(e, path))?;
        std::fs::rename(&tmp, path).map_err(|e| map_io_error(e, path))?;
        Ok(false)
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn last_folder(&self, purpose: &str) -> Option<PathBuf> {
        lock(&self.last_folder).get(purpose).cloned()
    }

    /// 与 `pick` 同路：Save 票答 `Cancelled`（首版平权），不写字节。
    fn save(&self, request: PickRequest, _bytes: Vec<u8>) -> PickId {
        self.pick(request)
    }

    /// `true`：Open 票回传沙箱内真实路径，`read()` 可重开（0.7.3 override 回 `Answer::Paths` 同）。
    fn can_pick(&self) -> bool {
        true
    }

    fn browser_saves(&self) -> bool {
        false
    }
}