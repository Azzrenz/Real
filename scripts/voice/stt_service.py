#!/usr/bin/env python3
"""Real 语音识别服务 —— 本机 loopback，音频不出机器。

前端把录音（16k PCM WAV）base64 后 POST 过来，这里用 faster-whisper 转
文字返回。模型首次调用时懒加载（whisper small / int8，约 470MB，走
HF_ENDPOINT=hf-mirror.com 镜像），常驻内存后单句转写亚秒级。

跑在 127.0.0.1:8947，只听本机回环。由 Real 客户端（Rust 壳）按需拉起，
也可以手动跑：  .venv/Scripts/python.exe stt_service.py
"""
import base64
import io
import json
import os
import threading
from pathlib import Path
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

# 模型下载走国内镜像（本机没放本地模型目录时仍可退回在线拉取）
os.environ.setdefault("HF_ENDPOINT", "https://hf-mirror.com")

from faster_whisper import WhisperModel  # noqa: E402

PORT = 8947
# 模型落本地目录（ct2 格式：config.json / model.bin / tokenizer.json / vocabulary.txt）——
# 启动不依赖 HuggingFace API（镜像会限流 429），离线也能用。
LOCAL_MODEL = Path(__file__).resolve().parent / "models" / "faster-whisper-small"
_model = None
_lock = threading.Lock()


def get_model():
    global _model
    if _model is None:
        with _lock:
            if _model is None:
                source = str(LOCAL_MODEL) if (LOCAL_MODEL / "model.bin").exists() else "small"
                print(f"[stt] loading whisper small (int8) from {source} ...", flush=True)
                _model = WhisperModel(
                    source,
                    device="cpu",
                    compute_type="int8",
                    cpu_threads=min(12, os.cpu_count() or 8),
                )
                print("[stt] model ready", flush=True)
    return _model


class Handler(BaseHTTPRequestHandler):
    def _send(self, code, obj):
        body = json.dumps(obj, ensure_ascii=False).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path == "/health":
            self._send(200, {"ok": True, "model_loaded": _model is not None})
        else:
            self._send(404, {"error": "not found"})

    def do_POST(self):
        if self.path != "/transcribe":
            self._send(404, {"error": "not found"})
            return
        try:
            n = int(self.headers.get("Content-Length", "0"))
            raw = self.rfile.read(n)
            payload = json.loads(raw.decode("utf-8"))
            wav = base64.b64decode(payload.get("wav_b64", ""))
            language = payload.get("language") or None
            if not wav:
                self._send(400, {"error": "empty audio"})
                return
            model = get_model()
            # 延迟调优（2026-12-16）：默认 beam_size=5 + VAD 模型 + 语种自动检测，3 秒中文音频
            # 实测 ~4.0s；改成贪心解码、不做 VAD（前端已有静音断句）、有语言提示时锁定语种，
            # 实测 ~1.35s（12 线程）。短指令场景质量无差别（同音字仍由口令兜底表接住）。
            kw = dict(
                beam_size=1,
                best_of=1,
                temperature=0.0,
                without_timestamps=True,
                condition_on_previous_text=False,
                vad_filter=False,
            )
            if language:
                kw["language"] = language
            segments, info = model.transcribe(io.BytesIO(wav), **kw)
            text = "".join(s.text for s in segments).strip()
            self._send(200, {"text": text, "language": info.language})
        except Exception as e:  # 任何异常都以 JSON 报给前端，不让连接裸断
            self._send(500, {"error": str(e)})

    def log_message(self, fmt, *args):
        pass  # 安静：别往 Real 的控制台刷请求日志


if __name__ == "__main__":
    print(f"[stt] listening on 127.0.0.1:{PORT}", flush=True)
    # 启动即预热模型（后台线程，不挡端口就绪）：首个请求就不用等十几秒加载。
    threading.Thread(target=get_model, daemon=True).start()
    ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
