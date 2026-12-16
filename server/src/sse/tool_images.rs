//! 工具调用涉及哪些图像文件（「过程可见」）：读图、截屏、切图/裁剪产物……
//!
//! 前端工具卡一直只显示「读/写/执行」的文字行；图片只有两类会露脸：
//! ① `read` 读图片、`computer` 截屏 走视觉附件回灌给模型（UI 完全看不到）；
//! ② 写盘到图片的工具（靠产物清单缩略图）。
//! 用户要求：模型在干活过程里看过/拆过/生成了哪些图，要能在过程里看到。
//!
//! 这里只做**事实收集**：从工具入参 + 结果文本里找出现存的图片路径（读图/截屏路径、
//! 脚本打印出的切图输出路径等），交给 `tool` 事件带上前端做缩略图/大图查看。
//! 不做猜测、不读像素内容：路径必须真实存在且是可显示的图片扩展名。

use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// 单次工具调用最多挂多少张图（切图/九宫格够用，避免异常输出把事件撑爆）。
pub const MAX_IMAGES: usize = 24;
/// 单张图片大小上限：太大不往 UI 挂（不让一次工具事件拖垮渲染）。
const MAX_BYTES: u64 = 48 * 1024 * 1024;

const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff"];

/// 扩展名是否属于可显示的图片。
pub fn is_image_path(p: &str) -> bool {
    Path::new(p)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

fn mime_of(p: &str) -> &'static str {
    match Path::new(p)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("gif") => "image/gif",
        Some("tif") | Some("tiff") => "image/tiff",
        _ => "image/png",
    }
}

fn abs_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(r#"(?i)(?:[a-z]:[\\/]|\\\\|/)[^\s"'<>|*?\r\n]+?\.(?:png|jpe?g|webp|bmp|gif|tiff?)"#)
            .expect("abs image path regex")
    })
}

fn rel_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(r#"(?i)(?:[\w\p{Han}.\-]+[\\/])*[\w\p{Han}.\-]+\.(?:png|jpe?g|webp|bmp|gif|tiff?)"#)
            .expect("rel image path regex")
    })
}

fn trim_candidate(s: &str) -> String {
    s.trim()
        .trim_matches(|c| c == '"' || c == '\'' || c == '`')
        .trim_end_matches(['.', ',', ';', ':', ')', ']', '}', '）', '】', '。', '，', '；', '：'])
        .to_string()
}

/// 是不是一个「可能指向本机文件」的路径形态（避免把普通英文句子当路径）。
fn looks_like_path(s: &str) -> bool {
    s.len() >= 5
        && !s.contains('\n')
        && (s.starts_with("file:///")
            || s.starts_with("\\\\")
            || s.starts_with('/')
            || (s.len() > 2 && s.as_bytes()[0].is_ascii_alphabetic() && s.as_bytes()[1] == b':'))
}

fn resolve_existing(raw: &str, bases: &[PathBuf]) -> Option<(PathBuf, String)> {
    let mut s = trim_candidate(raw);
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = s.strip_prefix("file:///") {
        // file:///D:/x.png → D:/x.png（Windows 盘符前多一个斜杠）
        let rest = rest.trim_start_matches('/');
        s = rest.to_string();
    }
    let p = PathBuf::from(&s);
    let mut candidates: Vec<PathBuf> = Vec::new();
    if p.is_absolute() || looks_like_path(&s) {
        candidates.push(p.clone());
    } else {
        for b in bases {
            candidates.push(b.join(&s));
        }
    }
    for c in candidates {
        let Ok(meta) = std::fs::metadata(&c) else { continue };
        if !meta.is_file() || meta.len() > MAX_BYTES {
            continue;
        }
        if !is_image_path(&c.to_string_lossy()) {
            continue;
        }
        // 回传路径用候选自身的写法（转成 / 兼容前端 convertFileSrc），保证与输入/输出里
        // 看到的路径一致；去重按规范化后的绝对路径（Windows 大小写不敏感）。
        let shown = c.to_string_lossy().replace('\\', "/");
        let key = shown.to_lowercase();
        return Some((c, format!("{key}\u{0}{shown}")));
    }
    None
}

fn scan_paths(text: &str, out: &mut Vec<String>) {
    for m in abs_re().find_iter(text) {
        let s = trim_candidate(m.as_str());
        if looks_like_path(&s) && is_image_path(&s) {
            out.push(s);
        }
    }
    for m in rel_re().find_iter(text) {
        let s = m.as_str();
        let start = m.start();
        // 绝对路径的后半段（前面紧跟 / \ 或盘符:）已经在 abs_re 里捞过，这里跳过防重复。
        let prev = text[..start].chars().next_back();
        if matches!(prev, Some('/') | Some('\\') | Some(':')) {
            continue;
        }
        let c = trim_candidate(s);
        if c.len() >= 5 && is_image_path(&c) {
            out.push(c);
        }
    }
}

/// 文件正文类键：写的是一整篇内容，里面的图片路径只是"文本里提到了"，不代表这一步看过/产出了它。
const CONTENT_KEYS: &[&str] = &[
    "content", "new_string", "old_string", "old", "new", "replacement", "replace", "find", "text",
    "body", "patch", "diff", "change_spec",
];

fn collect_strings(v: &Value, out: &mut Vec<String>, depth: usize) {
    if depth > 8 {
        return;
    }
    match v {
        Value::String(s) => {
            // 超长字符串（整段命令）只截前 64KB 扫，足以包含路径且不拖慢正则。
            out.push(s.chars().take(64 * 1024).collect());
        }
        Value::Array(a) => {
            for x in a {
                collect_strings(x, out, depth + 1);
            }
        }
        Value::Object(m) => {
            for (k, x) in m {
                if CONTENT_KEYS.contains(&k.as_str()) {
                    continue;
                }
                collect_strings(x, out, depth + 1);
            }
        }
        _ => {}
    }
}

/// 从一次工具调用的入参与结果文本里收集现存的图像文件，返回事件载荷里的 `images` 数组：
/// `[{ "path": "D:/…/a.png", "mime": "image/png", "name": "a.png" }]`（最多 [`MAX_IMAGES`] 条）。
///
/// - `args`：工具入参（路径、命令、代码等字符串都会被扫）；
/// - `texts`：工具结果摘要 + 各文本段（脚本 stdout 打印的切图路径、截屏说明里的路径都在这里）；
/// - `base_dirs`：相对路径基准（工作区根 / 命令 workdir），只用于相对路径解析。
pub fn collect_images(args: &Value, texts: &[String], base_dirs: &[PathBuf]) -> Vec<Value> {
    let mut raws: Vec<String> = Vec::new();
    // 1) 入参里的整串值（可能本身就是一个带空格的路径）
    let mut arg_strings: Vec<String> = Vec::new();
    collect_strings(args, &mut arg_strings, 0);
    for s in &arg_strings {
        scan_paths(s, &mut raws);
        let t = trim_candidate(s);
        if looks_like_path(&t) && is_image_path(&t) {
            raws.insert(0, t);
        }
    }
    // 2) 结果文本（摘要 / content 文本段）：截屏说明、read 图片说明、run 输出里的切图路径
    for t in texts {
        scan_paths(t, &mut raws);
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<Value> = Vec::new();
    for raw in raws {
        if out.len() >= MAX_IMAGES {
            break;
        }
        let Some((p, key)) = resolve_existing(&raw, base_dirs) else { continue };
        if !seen.insert(key) {
            continue;
        }
        let shown = p.to_string_lossy().replace('\\', "/");
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| shown.clone());
        out.push(json!({
            "path": shown,
            "mime": mime_of(&shown),
            "name": name,
        }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_png(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("real_tool_images_{}_{}", std::process::id(), tag));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join(format!("{tag}.png"));
        // 最小 PNG 头（只需存在且扩展名是图片；不解析像素）
        let _ = std::fs::write(&p, [0x89u8, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
        p
    }

    #[test]
    fn picks_read_image_path_from_args() {
        let p = temp_png("read");
        let args = json!({ "paths": [p.to_string_lossy()] });
        let imgs = collect_images(&args, &[], &[]);
        assert_eq!(imgs.len(), 1, "read 图片路径应被收进图像清单");
        let shown = imgs[0]["path"].as_str().unwrap();
        assert!(shown.to_lowercase().ends_with("read.png"), "path={shown}");
        assert_eq!(imgs[0]["name"], "read.png");
        assert_eq!(imgs[0]["mime"], "image/png");
    }

    #[test]
    fn picks_paths_printed_by_script_output() {
        let a = temp_png("tile_a");
        let b = temp_png("tile_b");
        let text = format!(
            "exit 0\n切图完成，输出：\n{}\n{}\n[建议] 查看 tile_a.png",
            a.to_string_lossy(),
            b.to_string_lossy()
        );
        let imgs = collect_images(&json!({ "command": "python crop.py" }), &[text], &[]);
        let paths: Vec<&str> = imgs.iter().filter_map(|v| v["path"].as_str()).collect();
        assert_eq!(imgs.len(), 2, "两条打印路径都应收入：{paths:?}");
        assert!(paths.iter().any(|p| p.to_lowercase().ends_with("tile_a.png")));
        assert!(paths.iter().any(|p| p.to_lowercase().ends_with("tile_b.png")));
    }

    #[test]
    fn resolves_relative_path_against_base_dirs() {
        let p = temp_png("rel");
        let dir = p.parent().unwrap().to_path_buf();
        let _ = std::fs::write(dir.join("rel_out.png"), [0x89u8, 0x50, 0x4e, 0x47]);
        let imgs = collect_images(&json!({}), &["saved rel_out.png".into()], &[dir]);
        assert_eq!(imgs.len(), 1, "相对路径应按基准目录解析");
        assert!(imgs[0]["path"].as_str().unwrap().to_lowercase().ends_with("rel_out.png"));
    }

    #[test]
    fn ignores_missing_and_non_image_files() {
        let dir = std::env::temp_dir().join(format!("real_tool_images_{}_x", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let txt = dir.join("note.txt");
        let _ = std::fs::write(&txt, "hi");
        let missing = dir.join("nope.png");
        let texts = vec![format!("{} {}", txt.to_string_lossy(), missing.to_string_lossy())];
        let imgs = collect_images(&json!({ "path": txt.to_string_lossy() }), &texts, &[dir]);
        assert!(imgs.is_empty(), "不存在/非图片文件不应进清单：{imgs:?}");
    }

    #[test]
    fn dedupes_same_file_mentioned_twice() {
        let p = temp_png("dup");
        let s = p.to_string_lossy().to_string();
        let imgs = collect_images(&json!({ "path": s }), &[format!("📎 {s}（image/png）已回灌")], &[]);
        assert_eq!(imgs.len(), 1, "同一文件只保留一条");
    }
}
