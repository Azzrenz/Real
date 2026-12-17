//! 语音识别桥：把前端录好的 WAV（base64）转给本机 stt_service.py（SenseVoice int8 ONNX）。
//!
//! 服务按需拉起：8947 没人听就 spawn `scripts/voice/.venv/Scripts/python.exe
//! stt_service.py`。模型（SenseVoice int8）在该服务首次请求时懒加载，之后
//! 常驻内存、单句亚秒级。音频全程不出本机（loopback）。

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const VOICE_PORT: u16 = 8947;
static SPAWNING: AtomicBool = AtomicBool::new(false);

fn voice_alive() -> bool {
    TcpStream::connect_timeout(
        &format!("127.0.0.1:{VOICE_PORT}").parse().unwrap(),
        Duration::from_millis(300),
    )
    .is_ok()
}

/// venv 的 python：安装后与主程序同级（`<exe目录>/voice/.venv`），开发态回落仓库路径。
fn python_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            out.push(dir.join("voice").join(".venv").join("Scripts").join("python.exe"));
            // 开发态：client/src-tauri/target/{debug,release}/ → 仓库根/scripts/voice/
            out.push(dir.join("..\\..\\..\\..\\scripts\\voice\\.venv\\Scripts\\python.exe"));
        }
    }
    out.push(PathBuf::from("D:\\Real\\scripts\\voice\\.venv\\Scripts\\python.exe"));
    out
}

/// `<voice>/.venv/Scripts/python.exe` → `<voice>/stt_service.py`
fn script_for(py: &PathBuf) -> Option<PathBuf> {
    let voice_dir = py.parent()?.parent()?.parent()?;
    let s = voice_dir.join("stt_service.py");
    if s.exists() { Some(s) } else { None }
}

/// 确保识别服务在线（幂等；spawn 放后台线程，不挡调用方）。
pub fn ensure_voice_service() {
    if voice_alive() || SPAWNING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        for py in python_candidates() {
            if !py.exists() {
                continue;
            }
            let Some(script) = script_for(&py) else {
                continue;
            };
            let mut cmd = Command::new(&py);
            cmd.arg(&script)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(windows)]
            cmd.creation_flags(CREATE_NO_WINDOW);
            if cmd.spawn().is_ok() {
                // 最多等 8s 让端口就绪（模型加载发生在首个请求，不在这 8s 里）
                let deadline = Instant::now() + Duration::from_secs(8);
                while Instant::now() < deadline {
                    if voice_alive() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
                break;
            }
        }
        SPAWNING.store(false, Ordering::SeqCst);
    });
}

/// 标准字母表 base64 解码（自实现，免引依赖；输入来自自家前端，干净）。
fn b64_decode(s: &str) -> Result<Vec<u8>, String> {
    fn val(c: u8) -> Result<u32, String> {
        match c {
            b'A'..=b'Z' => Ok((c - b'A') as u32),
            b'a'..=b'z' => Ok((c - b'a' + 26) as u32),
            b'0'..=b'9' => Ok((c - b'0' + 52) as u32),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err("非法 base64 字符".into()),
        }
    }
    let bytes: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        if chunk.len() != 4 {
            return Err("base64 长度不对".into());
        }
        if chunk[3] == b'=' {
            if chunk[2] == b'=' {
                let n = (val(chunk[0])? << 18) | (val(chunk[1])? << 12);
                out.push((n >> 16) as u8);
            } else {
                let n = (val(chunk[0])? << 18) | (val(chunk[1])? << 12) | (val(chunk[2])? << 6);
                out.push((n >> 16) as u8);
                out.push((n >> 8) as u8);
            }
        } else {
            let n = (val(chunk[0])? << 18) | (val(chunk[1])? << 12) | (val(chunk[2])? << 6) | val(chunk[3])?;
            out.push((n >> 16) as u8);
            out.push((n >> 8) as u8);
            out.push(n as u8);
        }
    }
    Ok(out)
}

/// 极简 HTTP/1.1 POST（自家 loopback 服务，够用；不引 HTTP 客户端依赖）。
fn http_post_json(path: &str, body: &str) -> Result<String, String> {
    let mut stream = TcpStream::connect(("127.0.0.1", VOICE_PORT))
        .map_err(|e| format!("连不上语音识别服务：{e}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(60)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(15)))
        .map_err(|e| e.to_string())?;
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("发送音频失败：{e}"))?;
    let mut buf = Vec::new();
    stream
        .read_to_end(&mut buf)
        .map_err(|e| format!("读识别结果失败：{e}"))?;
    let raw = String::from_utf8_lossy(&buf).into_owned();
    Ok(raw.split("\r\n\r\n").nth(1).unwrap_or("").to_string())
}

/// 转写一段 WAV（base64）→ 文本。失败给中文原因，前端直接 toast。
/// `language`：中文环境传 "zh"，跳过语种检测（实测快约一倍）；缺省走自动检测。
#[tauri::command]
pub async fn voice_transcribe(audio_b64: String, language: Option<String>) -> Result<String, String> {
    let wav = b64_decode(&audio_b64)?;
    if wav.is_empty() {
        return Err("没有收到音频数据".into());
    }
    ensure_voice_service();
    // 服务可能刚被拉起：最多等 10s
    let deadline = Instant::now() + Duration::from_secs(10);
    while !voice_alive() {
        if Instant::now() > deadline {
            return Err("语音识别服务未就绪（scripts/voice 尚未安装？）".into());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let lang = language
        .as_deref()
        .map(str::trim)
        .filter(|l| !l.is_empty() && l.len() <= 8 && l.chars().all(|c| c.is_ascii_alphabetic() || c == '-'));
    let payload = serde_json::json!({ "wav_b64": audio_b64, "language": lang }).to_string();
    let resp = tauri::async_runtime::spawn_blocking(move || http_post_json("/transcribe", &payload))
        .await
        .map_err(|e| format!("识别任务失败：{e}"))??;
    let v: serde_json::Value =
        serde_json::from_str(&resp).map_err(|e| format!("识别返回格式异常：{e}"))?;
    if let Some(err) = v.get("error").and_then(|x| x.as_str()) {
        return Err(format!("识别失败：{err}"));
    }
    Ok(v.get("text").and_then(|x| x.as_str()).unwrap_or("").to_string())
}
