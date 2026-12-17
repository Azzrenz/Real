#!/usr/bin/env python3
"""Real 语音识别服务 —— 本机 loopback，音频不出机器。

前端把录音（16k PCM WAV）base64 后 POST 过来，这里转文字返回。

主引擎：SenseVoice-Small（sherpa-onnx int8 ONNX，约 229MB，常驻内存）。
- 中文 / 英文 / 中英混说自动识别，英文术语保持英文原样；
- 模型自带标点断句与 ITN（「十点半」→「10点半」、阿拉伯数字更自然）；
- CPU 上 8 秒音频约 0.2~0.4s，边说边出字（前端每 ~0.65s 重转写当前整段）。
模型缺失或加载失败时回落到 faster-whisper small（faster-whisper int8）。

跑在 127.0.0.1:8947，只听本机回环。由 Real 客户端（Rust 壳）按需拉起，
也可以手动跑：  .venv/Scripts/python.exe stt_service.py
"""
import base64
import io
import json
import os
import threading
import wave
from pathlib import Path
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

# 模型下载走国内镜像（本机没放本地模型目录时仍可退回在线拉取）
os.environ.setdefault("HF_ENDPOINT", "https://hf-mirror.com")

try:
    # 繁→简兜底（直出偶尔夹繁体/异体字；zhconv 纯 Python 保证简体）
    from zhconv import convert as _zh_convert
except Exception:  # pragma: no cover - 没装也不影响识别，只是不做字形归一
    _zh_convert = None

PORT = 8947
HERE = Path(__file__).resolve().parent
SENSE_MODEL = HERE / "models" / "sensevoice" / "model.int8.onnx"
SENSE_TOKENS = HERE / "models" / "sensevoice" / "tokens.txt"
LOCAL_MODEL = HERE / "models" / "faster-whisper-small"

_sense = None
_whisper = None
_model_lock = threading.Lock()
_decode_lock = threading.Lock()


def get_sense():
    """SenseVoice-Small（sherpa-onnx int8）。返回 None 表示模型文件不在或运行时缺失。"""
    global _sense
    if _sense is None:
        with _model_lock:
            if _sense is None and SENSE_MODEL.exists() and SENSE_TOKENS.exists():
                try:
                    import sherpa_onnx

                    print(f"[stt] loading SenseVoice int8 from {SENSE_MODEL} ...", flush=True)
                    _sense = sherpa_onnx.OfflineRecognizer.from_sense_voice(
                        model=str(SENSE_MODEL),
                        tokens=str(SENSE_TOKENS),
                        num_threads=min(8, os.cpu_count() or 4),
                        use_itn=True,
                        language="auto",
                        debug=False,
                    )
                    print("[stt] SenseVoice ready", flush=True)
                except Exception as e:  # pragma: no cover - 运行环境缺依赖时回落 whisper
                    print(f"[stt] SenseVoice unavailable: {e}", flush=True)
                    _sense = None
                    return None
    return _sense


def get_whisper():
    global _whisper
    if _whisper is None:
        with _model_lock:
            if _whisper is None:
                from faster_whisper import WhisperModel

                source = str(LOCAL_MODEL) if (LOCAL_MODEL / "model.bin").exists() else "small"
                print(f"[stt] loading whisper small (int8) from {source} ...", flush=True)
                _whisper = WhisperModel(
                    source,
                    device="cpu",
                    compute_type="int8",
                    cpu_threads=min(8, os.cpu_count() or 8),
                )
                print("[stt] whisper ready", flush=True)
    return _whisper


def get_model():
    """启动预热用：优先 SenseVoice。"""
    return get_sense() or get_whisper()


def _wav_to_float(wav: bytes):
    with wave.open(io.BytesIO(wav), "rb") as w:
        if w.getsampwidth() != 2:
            raise ValueError("only 16-bit PCM wav is supported")
        channels = w.getnchannels()
        rate = w.getframerate()
        raw = w.readframes(w.getnframes())
    import array

    samples = array.array("h")
    samples.frombytes(raw)
    if channels > 1:
        samples = samples[::channels]
    if rate != 16000:
        # 前端固定送 16k；万一不是，做最邻近重采样兜底
        step = rate / 16000.0
        n = int(len(samples) / step)
        samples = array.array("h", (samples[min(len(samples) - 1, int(i * step))] for i in range(n)))
    return [x / 32768.0 for x in samples]


def _polish(text: str, lang_hint: str | None) -> str:
    text = text.strip()
    # 去掉 SenseVoice 偶尔带出的语言/情感/事件特殊标记（正常已由运行时剥离）
    for tag in ("<|zh|>", "<|en|>", "<|yue|>", "<|ja|>", "<|ko|>", "<|NEUTRAL|>", "<|Speech|>"):
        text = text.replace(tag, "")
    text = text.strip()
    if _zh_convert and text and (lang_hint == "zh" or any("\u4e00" <= c <= "\u9fff" for c in text)):
        text = _zh_convert(text, "zh-cn")
    return text


def transcribe(wav: bytes, language: str | None):
    sense = get_sense()
    if sense is not None:
        # SenseVoice 的 auto 对单句中英混说判断很稳（纯英文句子也保持英文原文+英文标点）
        samples = _wav_to_float(wav)
        with _decode_lock:
            stream = sense.create_stream()
            stream.accept_waveform(16000, samples)
            sense.decode_stream(stream)
            result = stream.result
        return _polish(result.text, language), (result.lang or "").strip("<>|"), "sensevoice"

    # ── 回落：faster-whisper small ──
    model = get_whisper()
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
        if language.startswith("zh"):
            kw["initial_prompt"] = "以下是普通话的句子，请使用简体中文转写。"
    segments, info = model.transcribe(io.BytesIO(wav), **kw)
    text = "".join(s.text for s in segments).strip()
    return _polish(text, language), info.language, "whisper"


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
            self._send(
                200,
                {
                    "ok": True,
                    "engine": "sensevoice" if _sense is not None else ("whisper" if _whisper is not None else "loading"),
                    "model_loaded": _sense is not None or _whisper is not None,
                },
            )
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
            text, lang, engine = transcribe(wav, language)
            self._send(200, {"text": text, "language": lang, "engine": engine})
        except Exception as e:  # 任何异常都以 JSON 报给前端，不让连接裸断
            self._send(500, {"error": str(e)})

    def log_message(self, fmt, *args):
        pass  # 安静：别往 Real 的控制台刷请求日志


if __name__ == "__main__":
    print(f"[stt] listening on 127.0.0.1:{PORT}", flush=True)
    # 启动即预热模型（后台线程，不挡端口就绪）：首个请求就不用等加载。
    threading.Thread(target=get_model, daemon=True).start()
    ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
