use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};

mod voice;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Windows：子进程创建时不分配控制台。壳是 GUI 程序（windows_subsystem = "windows"），
/// 而 real-server.exe / git 都是控制台程序——直接 spawn 时系统会为它单开一个黑色 cmd 窗口。
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
use std::sync::Mutex;
use std::time::Duration;

use tauri::Manager;

/// 探测 8943 端口是否已有后端在监听（坑位 J52：客户端启动时自动拉起后端，
/// 否则重启电脑后只开客户端 → 前端所有 API 请求 Failed to fetch）
/// 2026-08-21：旧 real-server 可能残留占端口——此前确认是 real-server（/health 返回
/// real-server）才视为存活，否则 taskkill 杀掉并拉起 core。
/// 2026-08-23：**取消启动自动杀 server**——taskkill /IM 会全杀所有 real-server.exe，
/// 实测误杀正在跑题集任务的 DETACHED server（run12 fallback_signers 任务中途被杀成
/// 孤儿会话）。改为：端口有监听即视为后端存活（复用，不杀不拉）；只有端口完全空闲
/// 才由 ensure_backend 拉起。
/// 2026-09-04：端口 8933→8943——另一个本地服务与 Real 默认端口同为 8933，实测撞车
/// （遗留进程占 8933，real-client 连错后端，对话全记进对方库）。
fn backend_alive() -> bool {
    TcpStream::connect_timeout(&"127.0.0.1:8943".parse().unwrap(), Duration::from_millis(800)).is_ok()
}

/// 定位后端 exe 的候选路径。
///
/// 两种情况都要覆盖：
/// - **安装后**：后端作为 sidecar 与主程序同级（Tauri 把 externalBin 放在 exe 旁边）
/// - **开发时**：主程序在 `client/src-tauri/target/{debug,release}/`，
///   上溯四级到仓库根再进 `server/target/`
fn backend_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            // ① sidecar：与主程序同级（安装后的正常形态）
            out.push(dir.join("real-server.exe"));
            // ② 开发目录：client/src-tauri/target/debug/ → 仓库根/server/target/
            out.push(dir.join("..\\..\\..\\..\\server\\target\\release\\real-server.exe"));
            out.push(dir.join("..\\..\\..\\..\\server\\target\\debug\\real-server.exe"));
        }
    }
    out
}

/// 尝试拉起后端（幂等：8943 已监听则什么都不做）
fn ensure_backend() {
    if backend_alive() {
        return;
    }
    for cand in backend_candidates() {
        if cand.exists() {
            // 后端的工作目录 = 自己所在的目录：安装后读同级的 .env / 写同级的 real.db；
            // 开发时即 server/target/{debug,release}/，与 cargo run 的行为一致。
            let ws = cand
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| PathBuf::from("."));
            let mut cmd = Command::new(&cand);
            cmd.current_dir(&ws)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(windows)]
            cmd.creation_flags(CREATE_NO_WINDOW);
            match cmd.spawn()
            {
                Ok(_) => {
                    eprintln!("[real] 后端未运行，已自动拉起: {}", cand.display());
                    // 等 1.2s 让端口就绪
                    std::thread::sleep(Duration::from_millis(1200));
                    return;
                }
                Err(e) => eprintln!("[real] 拉起后端失败 {}: {}", cand.display(), e),
            }
        }
    }
    eprintln!("[real] 未找到后端程序，请先编译：cd server && cargo build --release");
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 坑位 J52：窗口创建前先确保后端在线（首次启动可能慢 1-2s，值得——避免 Failed to fetch）
    ensure_backend();

    tauri::Builder::default()
        // ：外链（充值页）由 opener 插件走系统默认浏览器——WebView 内
        // window.open 外部 URL 默认被拦（实测余额卡充值点不开）
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // 系统托盘：让"关闭"缩到托盘而非退出进程（2026-08-25 需求）
            if let Err(e) = setup_tray(app.handle()) {
                eprintln!("[real] 托盘创建失败: {e}");
            }
            // 语音识别服务（faster-whisper，本机 loopback:8947）：启动即后台拉起+预热模型，
            // 第一个 Ctrl+D 不用等冷启动。
            voice::ensure_voice_service();
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            open_skill_window,
            workspace_root,
            set_workspace,
            list_recent_files,
            workspace_overview,
            read_preview_text,
            read_preview_bytes,
            list_dir,
            list_drives,
            write_preview_text,
            open_file_window,
            save_file_as,
            reveal_in_folder,
            open_external_path,
            git_state,
            git_commit,
            progress_index,
            voice::voice_transcribe
        ])
        // 主窗口关闭改为隐藏到托盘（不退出进程）。
        // 技能详情等其它窗口不拦关闭，否则就成了"关不掉的隐形窗"。
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// 技能详情窗口的标签前缀，与 capabilities/skill-detail.json 的 `skill-detail-*` 对应。
const SKILL_WIN_PREFIX: &str = "skill-detail-";

/// 技能名 → 稳定的窗口标签（FNV-1a）：同名的复用同一窗口，不至于开出一堆。
fn skill_window_label(name: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in name.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{SKILL_WIN_PREFIX}{h:016x}")
}

/// 打开技能详情独立窗口（已存在则唤起）。技能名走初始化脚本注入，窗口渲染前就
/// 有值，前端不必为"我要显示哪个技能"再走一次 IPC。
///
/// 窗口由 Rust 建而非前端 `new WebviewWindow`：这样不需要给主窗口
/// `core:webview:allow-create-webview-window` 权限，创建逻辑也只有一处。
#[tauri::command]
async fn open_skill_window(app: tauri::AppHandle, name: String) -> Result<String, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("技能名不能为空".into());
    }
    let label = skill_window_label(&name);
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return Ok(label);
    }
    let init = format!(
        "window.__REAL_SKILL__ = {};",
        serde_json::to_string(&name).map_err(|e| e.to_string())?
    );
    tauri::WebviewWindowBuilder::new(&app, &label, tauri::WebviewUrl::App("index.html".into()))
        .title(format!("技能详情 · {name}"))
        .inner_size(860.0, 920.0)
        .min_inner_size(420.0, 320.0)
        .decorations(false)
        .initialization_script(init)
        .build()
        .map_err(|e| format!("创建技能详情窗口失败: {e}"))?;
    Ok(label)
}

/// 系统托盘：图标 + tooltip + 右键菜单（显示 / 退出）+ 左键点击切换显隐。
/// 关闭窗口时只隐藏（hide），由托盘负责恢复，进程不退出。
fn setup_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::TrayIconBuilder;

    let show_i = MenuItem::with_id(app, "show", "显示 Real", true, None::<&str>)?;
    let quit_i = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_i, &quit_i])?;

    // 复用 tauri.conf.json 里打包的默认窗口图标作为托盘图标（编译期已嵌入，无需运行时读文件）
    let icon = app
        .default_window_icon()
        .cloned()
        .expect("[real] 缺少默认窗口图标，无法创建托盘");

    // 菜单不 attach 到托盘（不用 TrayIconBuilder::menu）：Windows 上托盘自动弹菜单
    // 依赖托盘矩形坐标（hpopupmenu + tray rect），在 Win11 托盘溢出区会失效/错位——
    // 实测右键无菜单。改为完全手动：右键释放时 ContextMenu::popup 在光标处弹出
    // （坐标跟手，任何位置都正确）。菜单点击事件走全局监听（on_menu_event），
    // 与菜单是否附着托盘无关（tauri 全局 menu event listeners，见 tray/mod.rs register）。
    TrayIconBuilder::new()
        .icon(icon)
        .tooltip("Real Agent 工作台")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.unminimize();
                    let _ = w.set_focus();
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(move |tray, event| {
            // 右键释放：光标处手动弹菜单（退出等选项）
            if let tauri::tray::TrayIconEvent::Click {
                button: tauri::tray::MouseButton::Right,
                button_state: tauri::tray::MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(ww) = app.get_webview_window("main") {
                    use tauri::menu::ContextMenu;
                    let _ = menu.popup(ww.as_ref().window()); // WebviewWindow→Webview→Window
                }
                return;
            }
            // 左键/双击：一律唤起（show + 还原最小化 + 聚焦），永不 hide——
            // toggle 显隐会因连击/重复 Click 造成 show→hide 翻转 = 窗口闪烁。
            if matches!(
                event,
                tauri::tray::TrayIconEvent::Click { .. }
                    | tauri::tray::TrayIconEvent::DoubleClick { .. }
            ) {
                let app = tray.app_handle();
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.unminimize();
                    let _ = w.set_focus();
                }
            }
        })
        .build(app)?;
    Ok(())
}

// ============================================================================
//  结果区与文件预览要用的读取命令
//
//  这些都是**只读**的：结果区是"证据台"，它把工作区里已有的东西摊开给用户看，
//  不在这里生成、不在这里修改。
// ============================================================================

/// 工作区根。默认是**进程的工作目录**；`set_workspace` 可以覆盖它——
/// 壳层不去猜"用户的项目在哪"，那是主窗口（知道当前任务）的事。
static WORKSPACE_OVERRIDE: Mutex<Option<String>> = Mutex::new(None);

/// 递归时要跳过的目录名。它们要么是依赖、要么是构建产物、要么是运行期数据——
/// 扫进去只会让"工作空间概览"又慢又没意义（一个 node_modules 就能压倒整个项目）。
const SCAN_SKIP_DIRS: &[&str] = &[
    "node_modules", "target", ".git", "dist", "dist-ssr", ".playwright-mcp",
    ".real", ".agents", "toolscargo", "runtimes", "__pycache__",
    "models", "vendor", ".venv", "venv",
    // Windows system folders that sit at every drive root -- they are not the user's files and
    // have no business in a file tree.
    "$RECYCLE.BIN", "System Volume Information", "Config.Msi", "Recovery",
];

/// 递归深度上限。再深就不是"项目里的东西"了，顺带防住符号链接成环。
const SCAN_MAX_DEPTH: usize = 12;

/// "产物"认这几类：文档、表格、图片、PDF、Office。
/// 代码文件刻意不在内——产物页要回答"跑完这一轮我拿到了什么"，不是"仓库里有什么"。
fn is_artifact_ext(ext: &str) -> bool {
    matches!(
        ext,
        "md" | "markdown" | "txt" | "csv" | "html" | "htm" | "pdf"
            | "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp"
            | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp"
    )
}

/// 列表里的一行。字段名和前端 `RecentFile` 逐字对应。
#[derive(serde::Serialize)]
struct RecentFile {
    name: String,
    path: String,
    size: u64,
    /// unix **秒**——前端拿它 `new Date(sec * 1000)`。
    modified: u64,
}

/// 工作空间概览。字段名和前端 `Overview` 逐字对应。
#[derive(serde::Serialize)]
struct WorkspaceOverview {
    path: String,
    files: u64,
    dirs: u64,
    bytes: u64,
    /// 扩展名 → 文件数，降序取前 8。
    by_ext: Vec<(String, u64)>,
}

fn modified_secs(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn ext_lower(path: &std::path::Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

fn recent_entry(path: &std::path::Path, name: String, meta: &std::fs::Metadata) -> RecentFile {
    RecentFile {
        name,
        path: path.to_string_lossy().into_owned(),
        size: meta.len(),
        modified: modified_secs(meta),
    }
}

/// 工作区根：`set_workspace` 设过的优先，否则用进程的工作目录。
#[tauri::command]
async fn workspace_root() -> Result<String, String> {
    if let Some(p) = WORKSPACE_OVERRIDE.lock().ok().and_then(|g| g.clone()) {
        if !p.trim().is_empty() {
            return Ok(p);
        }
    }
    std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|e| format!("取不到工作目录：{e}"))
}

/// 把工作区根指到别处（例如当前任务的项目目录）。传空字符串即清除覆盖。
#[tauri::command]
async fn set_workspace(path: String) -> Result<(), String> {
    let p = path.trim().to_string();
    if let Ok(mut g) = WORKSPACE_OVERRIDE.lock() {
        *g = if p.is_empty() { None } else { Some(p) };
    }
    Ok(())
}

/// 产物页：递归找"文档类"文件，按修改时间倒序取前 `limit` 个。
/// 以 `.` 开头的目录整个跳过——里面没有"产物"。
#[tauri::command]
async fn list_recent_files(root: String, limit: Option<usize>) -> Result<Vec<RecentFile>, String> {
    let root = PathBuf::from(root);
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let cap = limit.unwrap_or(200).min(2000);
    let mut out: Vec<RecentFile> = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(root, 0)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > SCAN_MAX_DEPTH {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            let name = entry.file_name().to_string_lossy().into_owned();
            if meta.is_dir() {
                if !name.starts_with('.') && !SCAN_SKIP_DIRS.contains(&name.as_str()) {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if is_artifact_ext(&ext_lower(&path)) {
                out.push(recent_entry(&path, name, &meta));
            }
        }
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    out.truncate(cap);
    Ok(out)
}

/// 工作空间页：文件数 / 目录数 / 总字节 / 扩展名分布（前 8）。
#[tauri::command]
async fn workspace_overview(root: String) -> Result<WorkspaceOverview, String> {
    let root_path = PathBuf::from(&root);
    let mut files = 0u64;
    let mut dirs = 0u64;
    let mut bytes = 0u64;
    let mut by_ext: std::collections::HashMap<String, u64> = std::collections::HashMap::new();

    if root_path.is_dir() {
        let mut stack: Vec<(PathBuf, usize)> = vec![(root_path, 0)];
        while let Some((dir, depth)) = stack.pop() {
            if depth > SCAN_MAX_DEPTH {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(meta) = entry.metadata() else { continue };
                let name = entry.file_name().to_string_lossy().into_owned();
                if meta.is_dir() {
                    if !SCAN_SKIP_DIRS.contains(&name.as_str()) {
                        dirs += 1;
                        stack.push((path, depth + 1));
                    }
                    continue;
                }
                files += 1;
                bytes += meta.len();
                let ext = ext_lower(&path);
                let key = if ext.is_empty() { "(无扩展名)".to_string() } else { ext };
                *by_ext.entry(key).or_insert(0) += 1;
            }
        }
    }

    let mut list: Vec<(String, u64)> = by_ext.into_iter().collect();
    // 数量降序，同数量按名字升序——否则每次刷新顺序都可能变。
    list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    list.truncate(8);

    Ok(WorkspaceOverview {
        path: root,
        files,
        dirs,
        bytes,
        by_ext: list,
    })
}

/// 二进制预览：HTML / PDF / 图片走这条路，**必须**走字节——
/// PNG 当文本读出来不是"读不了"而是 null，而 SVG 当文本读又会变成一段 markup
/// 塞进 `<img>` 的 src。
#[tauri::command]
async fn read_preview_bytes(path: String) -> Result<Vec<u8>, String> {
    std::fs::read(&path).map_err(|e| format!("读取失败：{e}"))
}

/// 文本预览：markdown / 代码 / 纯文本。**不是合法 UTF-8 就返回 `None`**，
/// 由前端显示"不是文本"——不在这边猜编码，猜错会把二进制显示成一片乱码。
#[tauri::command]
async fn read_preview_text(path: String) -> Result<Option<String>, String> {
    let bytes = std::fs::read(&path).map_err(|e| format!("读取失败：{e}"))?;
    Ok(String::from_utf8(bytes).ok())
}

/// 长活动进度的**全局索引**：数据根下的 `progress_index.json`（默认 `D:\RealData`）。
///
/// 长活上报进度时自己把快照目录登记进来，所以面板**不必让用户手填路径**：
/// 读一次索引就知道机器上现在有哪些活在跑、分别在哪个工作区。返回原文，没有就 `None`。
///
/// 解析顺序必须与后端 `path::data_root` 一致（REAL_DATA_DIR > 设置面板标记 > D:\RealData
/// > %APPDATA%\real-agent），否则面板会读一个壳子自己编的位置——用户在设置里换了盘，
/// 面板就再也看不到进度了。
fn data_root_dir() -> Option<std::path::PathBuf> {
    if let Ok(d) = std::env::var("REAL_DATA_DIR") {
        if !d.trim().is_empty() {
            return Some(std::path::PathBuf::from(d.trim()));
        }
    }
    let roaming = std::env::var("APPDATA").ok().map(std::path::PathBuf::from);
    if let Some(base) = &roaming {
        let marker = base.join("real-agent").join("data_dir.txt");
        if let Ok(s) = std::fs::read_to_string(&marker) {
            let t = s.trim();
            if !t.is_empty() {
                return Some(std::path::PathBuf::from(t));
            }
        }
    }
    // 出厂默认：有 D 盘就落 D:\RealData（与后端同一条判据）
    if std::path::Path::new("D:\\").is_dir() {
        return Some(std::path::PathBuf::from("D:\\RealData"));
    }
    roaming.map(|b| b.join("real-agent"))
}

#[tauri::command]
async fn progress_index() -> Result<Option<String>, String> {
    let root = data_root_dir().ok_or_else(|| "取不到数据根目录".to_string())?;
    let p = root.join("progress_index.json");
    // 换根后旧索引还在 C 盘：只读回落，别让用户看到"活没了"
    let legacy = std::env::var("APPDATA")
        .ok()
        .map(|b| std::path::PathBuf::from(b).join("real-agent").join("progress_index.json"));
    for cand in [Some(p), legacy].into_iter().flatten() {
        if cand.exists() {
            return std::fs::read(&cand)
                .map(|b| String::from_utf8(b).ok())
                .map_err(|e| format!("读取失败：{e}"));
        }
    }
    Ok(None)
}

/// 文件树里的一行。字段名对着前端 `FileEntry` 逐字对应。
#[derive(serde::Serialize)]
struct DirEntryInfo {
    name: String,
    path: String,
    is_dir: bool,
    ext: String,
}

/// 列出目录的**直接子项**——只列一层，前端点开哪个目录才展开哪一层。
///
/// 不一次给全树：工作区动辄上万文件，全树要么卡住 IPC、要么在侧栏这一个面板里
/// 白等好几秒；逐层展开则是"点哪层付哪层的钱"，而且天然跟得上外部改动
/// （每次展开都现读，不会拿着几分钟前的缓存当现状）。
///
/// 目录在前、文件在后，各自按名字不区分大小写排序——和编辑器里的文件树一致。
/// 重目录（node_modules / target / .git …）**不返回**：展开它们只会把整棵树拖死，
/// 而且那里没有用户要看的"证据"。
#[tauri::command]
async fn list_dir(path: String) -> Result<Vec<DirEntryInfo>, String> {
    let entries = std::fs::read_dir(&path).map_err(|e| format!("读取目录失败：{e}"))?;
    let mut dirs: Vec<DirEntryInfo> = Vec::new();
    let mut files: Vec<DirEntryInfo> = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let is_dir = meta.is_dir();
        if is_dir && SCAN_SKIP_DIRS.contains(&name.as_str()) {
            continue;
        }
        let item = DirEntryInfo {
            name,
            path: p.to_string_lossy().into_owned(),
            is_dir,
            ext: if is_dir { String::new() } else { ext_lower(&p) },
        };
        if is_dir {
            dirs.push(item);
        } else {
            files.push(item);
        }
    }
    dirs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    files.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    dirs.extend(files);
    Ok(dirs)
}

/// 「此电脑」根：列出所有真实存在的盘符，给文件树当最外层。
///
/// 逐个探 `A:\`~`Z:\` 的 `exists()`，而不是拉 Win32 的逻辑驱动器位图：26 次 stat 的开销
/// 可以忽略，而且不引平台依赖——将来换平台也只是这一段换掉。空的读卡器槽位、没挂载的
/// 分区自然就不在列表里，不需要额外判断。
#[tauri::command]
async fn list_drives() -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for letter in b'A'..=b'Z' {
        let root = format!("{}:\\", letter as char);
        if std::path::Path::new(&root).exists() {
            out.push(root);
        }
    }
    Ok(out)
}

/// 在系统文件管理器里定位这个文件（资源管理器选中它本身，不是打开它）。
///
/// 走插件自己的 Rust API 而不是 `plugin:opener|reveal_item_in_dir`：那一路受 capability 的
/// **路径 scope** 约束，而这里要能打开"用户正在看的任意文件"（可能在项目目录、也可能在
/// C:\Program Files\Cubase 15），把 ACL 放开到全盘是更大的口子。命令留在壳层，
/// 判断"要不要允许打开"就落在一处，前端只表达意图。
#[tauri::command]
async fn reveal_in_folder(path: String) -> Result<(), String> {
    tauri_plugin_opener::reveal_item_in_dir(&path).map_err(|e| format!("打开文件夹失败：{e}"))
}

/// 用系统默认程序打开这个文件——"在外部打开"。
///
/// 与 `reveal_in_folder` 同一处理由：插件的前端命令需要路径 scope，这里改成壳层命令，
/// ACL 不必为"任意路径"开口子。`with` 传 None 即交给系统默认关联程序；
/// 文件不存在时插件会返回 IO 错误，由前端按"失败就安静记一笔"处理。
#[tauri::command]
async fn open_external_path(path: String) -> Result<(), String> {
    tauri_plugin_opener::open_path(&path, None::<&str>).map_err(|e| format!("外部打开失败：{e}"))
}

/// 把编辑器里的内容写回文件——侧栏的保存按钮走这里。
///
/// **这是侧栏唯一的写操作**，它存在的理由只有一个：Monaco 里改完能存回去。
/// 除此之外侧栏仍然是只读的（不放输入框、不放运行按钮，输入永远在左边）。
#[tauri::command]
async fn write_preview_text(path: String, content: String) -> Result<(), String> {
    std::fs::write(&path, content).map_err(|e| format!("保存失败：{e}"))
}

/// 文件预览独立窗口的标签前缀，与 capabilities/file-preview.json 的 `file-preview-*` 对应。
const FILE_WIN_PREFIX: &str = "file-preview-";

/// 路径 → 稳定的窗口标签（FNV-1a）：同一路径复用同一窗口，不至于开出一堆。
fn file_window_label(path: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in path.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{FILE_WIN_PREFIX}{h:016x}")
}

/// 在独立窗口里打开一个文件预览（已存在则唤起）。
///
/// 与 open_skill_window 同一构法：窗口由 Rust 建而非前端 `new WebviewWindow`，
/// 主窗口不需要 `core:webview:allow-create-webview-window` 权限。路径走初始化脚本
/// 注入，前端渲染前就有值。原生标题栏（decorations 不关），零自绘成本。
#[tauri::command]
async fn open_file_window(app: tauri::AppHandle, path: String) -> Result<String, String> {
    let path = path.trim().to_string();
    if path.is_empty() || !std::path::Path::new(&path).is_file() {
        return Err(format!("文件不存在：{path}"));
    }
    let label = file_window_label(&path);
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return Ok(label);
    }
    let name = std::path::Path::new(&path)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.clone());
    let init = format!(
        "window.__REAL_FILE__ = {};",
        serde_json::to_string(&path).map_err(|e| e.to_string())?
    );
    tauri::WebviewWindowBuilder::new(&app, &label, tauri::WebviewUrl::App("index.html".into()))
        .title(name.clone())
        .inner_size(1000.0, 900.0)
        .min_inner_size(420.0, 320.0)
        .initialization_script(init)
        .build()
        .map_err(|e| format!("创建预览窗口失败: {e}"))?;
    Ok(label)
}

/// 「另存为」：弹系统保存对话框，把当前预览的文件原样复制到用户选的位置。
///
/// 只做**字节级复制**，不经过前端读内容——几百 MB 的成片不需要进 IPC；路径 scope
/// 同 open_external_path 的理由，留在壳层。用户取消返回 Ok(None)，前端按取消静音处理。
#[tauri::command]
async fn save_file_as(path: String) -> Result<Option<String>, String> {
    let src = std::path::PathBuf::from(path.trim());
    if !src.is_file() {
        return Err(format!("文件不存在：{}", src.display()));
    }
    let default_name = src
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".into());
    tauri::async_runtime::spawn_blocking(move || {
        let target = rfd::FileDialog::new()
            .set_file_name(&default_name)
            .save_file();
        match target {
            Some(dest) => std::fs::copy(&src, &dest)
                .map(|_| Some(dest.to_string_lossy().into_owned()))
                .map_err(|e| format!("保存失败：{e}")),
            None => Ok(None),
        }
    })
    .await
    .map_err(|e| format!("保存失败：{e}"))?
}

// ============================================================================
//  侧栏的 git 集成：状态一览 + 手动提交
// ============================================================================

/// 跑一条 git 命令并取回 stdout。
///
/// **一律用 `-C <目录>` 指定仓库，不用 `set_current_dir`**：进程 cwd 是全局状态，
/// 而侧栏和主窗口会并发发命令——一个去切 cwd，另一个的命令就会在错的目录里跑。
fn git_in(dir: &str, args: &[&str]) -> Result<String, String> {
    let mut cmd = std::process::Command::new("git");
    cmd.arg("-C").arg(dir).args(args);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd
        .output()
        .map_err(|e| format!("执行 git 失败：{e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "git 命令失败".to_string()
        } else {
            err
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// 从任意文件路径找到它所在仓库的根目录。
fn git_root_of(path: &str) -> Result<String, String> {
    let dir = std::path::Path::new(path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .filter(|p| !p.is_empty())
        .ok_or_else(|| "这个路径没有父目录".to_string())?;
    let root = git_in(&dir, &["rev-parse", "--show-toplevel"])?;
    let root = root.trim().to_string();
    if root.is_empty() {
        Err("不在 git 仓库里".to_string())
    } else {
        Ok(root)
    }
}

#[derive(serde::Serialize)]
struct GitChange {
    /// 两字符状态码原样给出（` M` / `??` / `A ` …），怎么解释交给前端——
    /// 壳层不该替界面决定"U 算不算改动"这类口径。
    status: String,
    path: String,
}

#[derive(serde::Serialize)]
struct GitState {
    root: String,
    branch: String,
    changes: Vec<GitChange>,
}

/// 当前文件所在仓库的状态：根目录、分支、改动清单。
#[tauri::command]
async fn git_state(path: String) -> Result<GitState, String> {
    let root = git_root_of(&path)?;
    let branch = git_in(&root, &["rev-parse", "--abbrev-ref", "HEAD"])
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "HEAD".to_string());
    // `-z`：NUL 分隔，且**不做路径转义**。默认的换行分隔会把非 ASCII 路径写成
    // `"\345\211\257..."` 这种八进制转义，直接显示就是乱码（这个坑今天已经踩过一次）。
    let raw = git_in(&root, &["status", "--porcelain", "-z"])?;
    let mut changes = Vec::new();
    let mut fields = raw.split('\0').filter(|s| !s.is_empty());
    while let Some(entry) = fields.next() {
        if entry.len() < 3 {
            continue;
        }
        let (code, rest) = entry.split_at(2);
        // 重命名/复制的**原始路径**是紧随其后的另一个字段（实测：`R  new\0old\0`）——
        // 不吞掉它，下一轮就会把 `old` 当状态码、把剩余部分当路径，界面上凭空多一行乱码。
        if code.starts_with('R') || code.starts_with('C') {
            fields.next();
        }
        changes.push(GitChange {
            status: code.to_string(),
            path: rest.trim_start().to_string(),
        });
    }
    Ok(GitState {
        root,
        branch,
        changes,
    })
}

/// 提交整个仓库的改动，返回短哈希。
///
/// **只在用户填了说明之后才提交**（空说明直接拒绝）：一个自动的、无说明的提交把
/// "我改了什么"这件事直接从历史里抹掉了，比不提交更糟。范围是整仓（`add -A`），
/// 界面在提交前把"将提交 N 个文件"显示出来，用户看到的数就是实际提交的数。
#[tauri::command]
async fn git_commit(path: String, message: String) -> Result<String, String> {
    let msg = message.trim();
    if msg.is_empty() {
        return Err("提交说明不能为空".to_string());
    }
    let root = git_root_of(&path)?;
    git_in(&root, &["add", "-A"])?;
    git_in(&root, &["commit", "-m", msg])?;
    Ok(git_in(&root, &["rev-parse", "--short", "HEAD"])?
        .trim()
        .to_string())
}
