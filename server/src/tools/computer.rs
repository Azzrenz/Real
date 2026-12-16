//! 电脑操作（CUA）：默认**后台语义通道**（Windows UI Automation），不截屏、不挪鼠标、不抢焦点。
//!
//! 原则取自 Freefall 的 Background 默认模式 + CLEF 的 semantic 寻址：模型按
//! 「窗口 → 元素 #N → 控件自己暴露的 UIA Pattern」操作，不给坐标、不模拟键鼠。
//! 底下的 `scripts/computer_use.py` 同时保留截屏 + user32 输入，但那只属于
//! **接管模式**（`computer_use_mode=drive`，显式切换才放行；默认 background 直接拒绝坐标类动作）。
//!
//! 工具负责三件事：① 开关/模式闸门（设置 `computer_use` / `computer_use_mode`）；
//! ② 把动作转成脚本 JSON；③ 截屏结果按 `image_ref` 回灌（仅观察兜底）。
//!
//! 为什么是"一步一动作"而不是常驻守护：每一步都要经过模型判断下一步做什么，
//! 中间隔着一次 LLM 往返，常驻进程没有收益，反而留下没人收拾的会话。

use serde_json::{json, Value};
use std::path::PathBuf;

use crate::mcp::registry::BuiltinTool;

const SCRIPT: &str = include_str!("../../scripts/computer_use.py");
const SHOT_KEEP: usize = 40;

pub(crate) fn cua_dir() -> PathBuf {
    std::env::temp_dir().join("real_cua")
}

/// 脚本落到临时目录（内容变了就重写，升级即生效）。
pub(crate) fn script_file() -> std::io::Result<PathBuf> {
    let dir = cua_dir();
    std::fs::create_dir_all(&dir)?;
    let f = dir.join("computer_use.py");
    let stale = std::fs::read_to_string(&f).map(|s| s != SCRIPT).unwrap_or(true);
    if stale {
        std::fs::write(&f, SCRIPT)?;
    }
    Ok(f)
}

/// 选一个能用的 Python：环境变量优先，其次已知装好 Pillow 的那个，最后 PATH 上的。
pub(crate) fn python_exe() -> String {
    if let Ok(p) = std::env::var("REAL_PYTHON") {
        if !p.trim().is_empty() {
            return p.trim().to_string();
        }
    }
    let known = "D:/tools/python/python.exe";
    if std::path::Path::new(known).is_file() {
        return known.to_string();
    }
    "python".to_string()
}

pub struct ComputerTool;

/// 最近一次截屏的几何：模型看到的是**缩放后**的图，它给的坐标是图上像素，
/// 必须换算回屏幕像素再点 —— 否则 2560 宽的屏会整体点歪 1.6 倍。
/// （屏幕尺寸与缩放比是机器级事实，跨会话共用没问题。）
#[derive(Clone, Copy)]
struct Geom {
    /// 保存图宽 / 屏幕宽（= 1 表示没缩放）
    scale: f64,
    w: u64,
    h: u64,
    /// 截屏区域在虚拟桌面里的左上角（只截主屏时是 0,0；monitor=all 时是虚拟屏起点）
    ox: i64,
    oy: i64,
}

static LAST_GEOM: std::sync::Mutex<Option<Geom>> = std::sync::Mutex::new(None);

fn remember_geom(g: Geom) {
    if let Ok(mut slot) = LAST_GEOM.lock() {
        *slot = Some(g);
    }
}

fn last_geom() -> Option<Geom> {
    LAST_GEOM.lock().ok().and_then(|g| *g)
}

#[async_trait::async_trait]
impl BuiltinTool for ComputerTool {
    fn name(&self) -> &'static str {
        "computer"
    }

    fn description(&self) -> &'static str {
        "操作这台电脑（CUA），默认**后台语义模式**（Windows UI Automation）：不截屏、不挪鼠标、不抢焦点。\\
流程：`windows` 列窗口（拿 W#）→ `ui` 读某窗口的元素表（拿 #N）→ `act` 对该元素执行动作 → 需要时再 `ui` 看变化；不要盲点。\\
\n① `action=\"windows\"`：列出顶层窗口（`ref` = W1…、标题、hwnd、pid、是否前台）。\\
\n② `action=\"ui\"`（`window`=W# / hwnd 数字 / 标题片段，省略=前台窗口；可选 `query` 只列名字/角色/id 含该片段的元素；`max` 默认 100、`depth` 默认 14）：\\
  返回该窗口的 UIA 元素表，每条有 `ref`(#N)、`role`、`name`、可选 `id`(AutomationId)/`value`/`enabled`/`patterns`。\\
  `#N` 只对最近一次 `ui` 有效；界面变了旧引用会报错，重新 `ui` 即可。\\
\n③ `action=\"act\"`（`ref`=\"#N\"，`op` 省略=自动；或 `invoke`/`click`/`set_value`(需 `text`)/`toggle`/`select`/`expand`/`collapse`/`scroll_into_view`）：\\
  走控件自己暴露的 UIA Pattern 在后台执行（按钮 Invoke、输入框 Value.SetValue、菜单项 ExpandCollapse、列表/标签项 SelectionItem…），不移动真实光标、不抢前台。\\
  自动顺序：Invoke → SelectionItem → Toggle → ExpandCollapse → Legacy DoDefaultAction；元素禁用或没有可调用动作会明确报错。\\
\n`wait`（ms）可用。\\
`screenshot`（`monitor` 可填 primary/all/1/2…）只作观察兜底（按图看结果），不是默认路径。\\
坐标类 `click`/`double_click`/`right_click`/`move`/`drag`/`scroll`/`type`/`key` 仅在**接管模式**（设置 → 模型 → 电脑操作 → 模式 = drive）放行；后台模式（默认）直接拒绝（`[COMPUTER_MODE]`）——\\
此时去调应用的命令行/API 或找可调用元素，不要反复试坐标。\\
窗口没有可操作元素时会明确提示（Qt/自绘界面常见），不会退回坐标点击。\\
返回 JSON `{ok:true,...}` 或 `{ok:false,error}`；失败前缀 `[COMPUTER_USE_OFF]`（总开关关闭）、`[COMPUTER_MODE]`（后台模式拒绝坐标）、`[COMPUTER_PY]`（底座执行失败）。"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["windows", "ui", "act", "screenshot", "click", "double_click", "right_click", "move", "drag", "scroll", "type", "key", "wait", "cursor"]
                },
                "window": {"type": "string", "description": "ui 的目标窗口：windows 返回的 W#、hwnd 数字或标题片段；省略=当前前台窗口"},
                "query": {"type": "string", "description": "ui 过滤：只列 name/role/id 含该片段的元素（不区分大小写）"},
                "max": {"type": "integer", "description": "ui 最多返回多少条元素（默认 100，上限 200）"},
                "depth": {"type": "integer", "description": "ui 遍历深度（默认 14）"},
                "ref": {"type": "string", "description": "act 的目标元素引用，如 \"#3\"（来自最近一次 ui）"},
                "op": {
                    "type": "string",
                    "enum": ["invoke", "click", "set_value", "toggle", "select", "expand", "collapse", "scroll_into_view"],
                    "description": "act 的动作；省略=自动（Invoke→SelectionItem→Toggle→ExpandCollapse→Legacy）"
                },
                "text": {"type": "string", "description": "act set_value 要写入的文本；或接管模式 type 的文本"},
                "x": {"type": "integer"},
                "y": {"type": "integer"},
                "x2": {"type": "integer"},
                "y2": {"type": "integer"},
                "button": {"type": "string", "enum": ["left", "right", "middle"]},
                "keys": {"type": "string", "description": "组合键，用 + 连接，如 ctrl+s（仅接管模式）"},
                "delta": {"type": "integer"},
                "ms": {"type": "integer"},
                "monitor": {
                    "type": "string",
                    "description": "截图范围：默认主屏；\"all\"=全部显示器；\"1\"/\"2\"…=只截第 N 块屏"
                }
            },
            "required": ["action"]
        })
    }

    fn annotations(&self) -> Value {
        json!({"read_only": false, "destructive": false, "idempotent": false})
    }

    async fn run(&self, args: Value) -> Result<String, String> {
        // 开关 + 模式：设置面板（或库里）`computer_use=off` 时拒绝；默认后台语义模式，
        // 坐标/模拟键鼠类动作只在显式 `computer_use_mode=drive`（接管模式）才放行。
        let mut mode = "background".to_string();
        if let Some(pool) = crate::db::global_pool() {
            let off = crate::db::repos::get_setting(pool, "computer_use")
                .await
                .ok()
                .flatten()
                .map(|v| v == "off")
                .unwrap_or(false);
            if off {
                return Err(
                    "[COMPUTER_USE_OFF] 电脑操作已在设置里关闭（computer_use=off）。\
                     不要重试本工具；请让用户在 设置 → 模型 → 电脑操作 里打开。"
                        .to_string(),
                );
            }
            if let Ok(Some(m)) = crate::db::repos::get_setting(pool, "computer_use_mode").await {
                if m == "drive" {
                    mode = m;
                }
            }
        }
        let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if action.is_empty() {
            return Err("[COMPUTER_PY] 缺少 action".to_string());
        }
        if mode != "drive"
            && matches!(
                action.as_str(),
                "click" | "double_click" | "right_click" | "move" | "drag" | "scroll" | "type" | "key"
            )
        {
            return Err(format!(
                "[COMPUTER_MODE] 当前是后台语义模式（默认，不挪鼠标 / 不抢焦点）：坐标与模拟键鼠动作 `{action}` 已停用。\
                 改用 windows → ui → act（按元素后台做：invoke / set_value / toggle / select / expand / collapse / scroll_into_view）；\
                 确需接管光标和键盘，请让用户到 设置 → 模型 → 电脑操作 切到「接管模式」(computer_use_mode=drive)。"
            ));
        }
        let mut payload = args.clone();
        if action == "screenshot" {
            let dir = cua_dir().join("shots");
            std::fs::create_dir_all(&dir).map_err(|e| format!("[COMPUTER_PY] 建目录失败: {e}"))?;
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            let shot = dir.join(format!("shot_{stamp}.png"));
            if let Some(obj) = payload.as_object_mut() {
                obj.insert("path".into(), json!(shot.to_string_lossy()));
            }
            prune_shots(&dir);
        } else if matches!(
            action.as_str(),
            "click" | "double_click" | "right_click" | "move" | "drag"
        ) {
            // 带上次截屏的几何：坐标按图上像素给，底座换算回屏幕像素并拦越界。
            if let Some(g) = last_geom() {
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert("scale".into(), json!(g.scale));
                    obj.insert("screen_w".into(), json!(g.w));
                    obj.insert("screen_h".into(), json!(g.h));
                    obj.insert("origin_x".into(), json!(g.ox));
                    obj.insert("origin_y".into(), json!(g.oy));
                }
            }
        }
        let script = script_file().map_err(|e| format!("[COMPUTER_PY] 写底座脚本失败: {e}"))?;
        let py = python_exe();
        let py_for_msg = py.clone();
        let out = tokio::task::spawn_blocking(move || {
            std::process::Command::new(&py)
                .arg(&script)
                .arg(payload.to_string())
                .output()
        })
        .await
        .map_err(|e| format!("[COMPUTER_PY] 启动 Python 失败: {e}"))?
        .map_err(|e| format!("[COMPUTER_PY] 运行 Python 失败（{py_for_msg}）: {e}"))?;

        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if stdout.is_empty() {
            return Err(format!(
                "[COMPUTER_PY] 底座没有输出（exit={:?}）：{}",
                out.status.code(),
                stderr.chars().take(300).collect::<String>()
            ));
        }
        let v: Value = serde_json::from_str(&stdout)
            .map_err(|e| format!("[COMPUTER_PY] 输出不是 JSON（{e}）：{}", stdout.chars().take(200).collect::<String>()))?;
        if v.get("ok").and_then(|x| x.as_bool()) != Some(true) {
            let msg = v.get("error").and_then(|x| x.as_str()).unwrap_or("未知错误");
            return Err(format!("[COMPUTER_PY] {msg}"));
        }
        // 记下这次截屏的几何：后面所有坐标动作都按它换算。
        if action == "screenshot" {
            let w = v.get("width").and_then(|x| x.as_u64()).unwrap_or(0);
            let h = v.get("height").and_then(|x| x.as_u64()).unwrap_or(0);
            let sw = v.get("saved_width").and_then(|x| x.as_u64()).unwrap_or(0);
            if w > 0 && h > 0 {
                let scale = v
                    .get("scale")
                    .and_then(|x| x.as_f64())
                    .unwrap_or(if sw > 0 { sw as f64 / w as f64 } else { 1.0 });
                let ox = v.get("origin_x").and_then(|x| x.as_i64()).unwrap_or(0);
                let oy = v.get("origin_y").and_then(|x| x.as_i64()).unwrap_or(0);
                remember_geom(Geom { scale, w, h, ox, oy });
            }
        }
        // cursor 报的是**屏幕**像素；顺手给一份"图上像素"，省得模型拿它跟自己的图坐标对不上。
        if action == "cursor" {
            if let (Some(g), Some(x), Some(y)) = (
                last_geom(),
                v.get("x").and_then(|x| x.as_i64()),
                v.get("y").and_then(|x| x.as_i64()),
            ) {
                let mut out_v = v.clone();
                let ix = ((x - g.ox) as f64 * g.scale).round() as i64;
                let iy = ((y - g.oy) as f64 * g.scale).round() as i64;
                out_v["image"] = json!({"x": ix, "y": iy});
                return Ok(out_v.to_string());
            }
        }
        Ok(stdout)
    }

    /// 截屏 → 把 PNG 作为视觉附件回灌；模型看的是图，不是一段"已截屏"的空话。
    fn content_parts(&self, _args: &Value, output: &str) -> Option<Vec<crate::mcp::envelope::ContentPart>> {
        let v: Value = serde_json::from_str(output).ok()?;
        let path = v.get("path").and_then(|x| x.as_str())?;
        let bytes = std::fs::read(path).ok()?;
        let data_url = format!(
            "data:image/png;base64,{}",
            crate::tools::base::base64_encode(&bytes)
        );
        let w = v.get("width").and_then(|x| x.as_u64()).unwrap_or(0);
        let h = v.get("height").and_then(|x| x.as_u64()).unwrap_or(0);
        // 模型看到的是**保存下来的那张图**（可能被缩放过），坐标要按它的像素给。
        let iw = v.get("saved_width").and_then(|x| x.as_u64()).unwrap_or(w);
        let ih = v.get("saved_height").and_then(|x| x.as_u64()).unwrap_or(h);
        let mon_label = v.get("monitor").and_then(|x| x.as_str()).unwrap_or("primary");
        let scope = if mon_label == "all" {
            let ox = v.get("origin_x").and_then(|x| x.as_i64()).unwrap_or(0);
            let oy = v.get("origin_y").and_then(|x| x.as_i64()).unwrap_or(0);
            format!("全部显示器，起点 {ox},{oy}")
        } else if mon_label == "primary" {
            "主显示器".to_string()
        } else {
            format!("显示器 {mon_label}")
        };
        let geom_note = if iw != w || ih != h {
            format!("（{scope} {w}x{h} → 图 {iw}x{ih}，已缩放）")
        } else {
            format!("（{scope} {w}x{h}）")
        };
        // 多显示器时把每块屏的编号列出来：模型后续可 monitor="2" 只截那一块（更清晰）
        let mon_line = v
            .get("monitors")
            .and_then(|x| x.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|m| {
                        let i = m.get("i")?.as_u64()?;
                        let mw = m.get("w")?.as_u64()?;
                        let mh = m.get("h")?.as_u64()?;
                        let mx = m.get("x").and_then(|x| x.as_i64()).unwrap_or(0);
                        let my = m.get("y").and_then(|x| x.as_i64()).unwrap_or(0);
                        let prim = m.get("primary").and_then(|x| x.as_bool()).unwrap_or(false);
                        Some(format!(
                            "{i}={mw}x{mh}@{mx},{my}{}",
                            if prim { "(主)" } else { "" }
                        ))
                    })
                    .collect::<Vec<_>>()
                    .join(" · ")
            })
            .filter(|s| !s.is_empty())
            .map(|s| format!("\n显示器：{s}（截图时 monitor 传编号只截那一块，传 all 截全部）"))
            .unwrap_or_default();
        Some(vec![
            crate::mcp::envelope::ContentPart::text(format!(
                "📎 屏幕截图 {path}{geom_note}：已按附件回灌，直接看这张图；\
                 坐标按这张图的像素给（工具会换算成屏幕像素）；需要再看时 read 该路径即可。{mon_line}"
            )),
            crate::mcp::envelope::ContentPart::image_ref(data_url, "image/png"),
        ])
    }
}

fn prune_shots(dir: &std::path::Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let t = e.metadata().ok()?.modified().ok()?;
            Some((t, e.path()))
        })
        .collect();
    if files.len() <= SHOT_KEEP {
        return;
    }
    files.sort_by_key(|(t, _)| *t);
    for (_, p) in files.iter().take(files.len() - SHOT_KEEP) {
        let _ = std::fs::remove_file(p);
    }
}

/// 给 HTTP 截屏接口用（用户按快捷键触发，不经过模型）：截全屏 → PNG base64 data URL。
pub fn capture_screen_data_url() -> Result<serde_json::Value, String> {
    let dir = cua_dir().join("shots");
    std::fs::create_dir_all(&dir).map_err(|e| format!("建目录失败: {e}"))?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let shot = dir.join(format!("shot_{stamp}.png"));
    let script = script_file().map_err(|e| format!("写脚本失败: {e}"))?;
    let py = python_exe();
    let payload = serde_json::json!({"action": "screenshot", "path": shot.to_string_lossy()});
    let out = std::process::Command::new(&py)
        .arg(&script)
        .arg(payload.to_string())
        .output()
        .map_err(|e| format!("Python 启动失败（{py}）: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let v: serde_json::Value = serde_json::from_str(&stdout)
        .map_err(|_| format!("截屏失败: {}", String::from_utf8_lossy(&out.stderr).chars().take(200).collect::<String>()))?;
    if v.get("ok").and_then(|x| x.as_bool()) != Some(true) {
        return Err(format!("截屏失败: {stdout}"));
    }
    let bytes = std::fs::read(&shot).map_err(|e| format!("读截图失败: {e}"))?;
    let data_url = format!(
        "data:image/png;base64,{}",
        crate::tools::base::base64_encode(&bytes)
    );
    prune_shots(&dir);
    Ok(serde_json::json!({
        "ok": true,
        "data_url": data_url,
        "width": v.get("width"),
        "height": v.get("height"),
    }))
}
