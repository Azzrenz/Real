// 语音输入引擎：Ctrl+D / 喇叭按钮开关；「小易」口令直接发送。
//
// 链路：getUserMedia 采集 → 重采样 16k PCM16 → 静音自动停 → WAV → base64
// → Rust `voice_transcribe` → 本机 stt_service.py（faster-whisper，loopback）→ 文本。
// 音频不出机器。

import { invoke } from '@tauri-apps/api/core';

export type VoiceState = 'off' | 'listening' | 'processing';

const SAMPLE_RATE = 16000;
const MAX_MS = 15000; // 最长录 15s，防忘关
const MIN_MS = 400; // 短于 0.4s 当误触，不送识别
const SILENCE_MS = 700; // 连续静音 0.7s 自动停（原本 1.5s：说完白等一秒多才送识别）
const SILENCE_RMS = 350; // 16-bit PCM 的静音门限（够宽，不咬人声尾巴）

export interface VoiceHandlers {
  onState: (s: VoiceState) => void;
  onTranscript: (text: string) => void;
  onError: (message: string) => void;
}

function floatToInt16(input: Float32Array): Int16Array {
  const out = new Int16Array(input.length);
  for (let i = 0; i < input.length; i++) {
    out[i] = Math.max(-32768, Math.min(32767, Math.round(input[i] * 32767)));
  }
  return out;
}

function downsample(input: Float32Array, from: number, to: number): Int16Array {
  if (from === to) return floatToInt16(input);
  const ratio = from / to;
  const n = Math.floor(input.length / ratio);
  const out = new Int16Array(n);
  for (let i = 0; i < n; i++) {
    const p = i * ratio;
    const i0 = Math.floor(p);
    const i1 = Math.min(i0 + 1, input.length - 1);
    const v = input[i0] + (input[i1] - input[i0]) * (p - i0);
    out[i] = Math.max(-32768, Math.min(32767, Math.round(v * 32767)));
  }
  return out;
}

function encodeWav(chunks: Int16Array[], totalFrames: number): Uint8Array {
  const dataSize = totalFrames * 2;
  const buf = new ArrayBuffer(44 + dataSize);
  const view = new DataView(buf);
  const wstr = (off: number, s: string) => {
    for (let i = 0; i < s.length; i++) view.setUint8(off + i, s.charCodeAt(i));
  };
  wstr(0, 'RIFF');
  view.setUint32(4, 36 + dataSize, true);
  wstr(8, 'WAVE');
  wstr(12, 'fmt ');
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true); // PCM
  view.setUint16(22, 1, true); // mono
  view.setUint32(24, SAMPLE_RATE, true);
  view.setUint32(28, SAMPLE_RATE * 2, true); // byte rate
  view.setUint16(32, 2, true); // block align
  view.setUint16(34, 16, true); // bits
  wstr(36, 'data');
  view.setUint32(40, dataSize, true);
  let off = 44;
  for (const c of chunks) {
    for (let i = 0; i < c.length; i++) view.setInt16(off, c[i], true), (off += 2);
  }
  return new Uint8Array(buf);
}

function bytesToB64(bytes: Uint8Array): string {
  let s = '';
  const step = 0x8000;
  for (let i = 0; i < bytes.length; i += step) {
    s += String.fromCharCode(...bytes.subarray(i, i + step));
  }
  return btoa(s);
}

class VoiceEngine {
  private stream: MediaStream | null = null;
  private ctx: AudioContext | null = null;
  private processor: ScriptProcessorNode | null = null;
  private chunks: Int16Array[] = [];
  private totalFrames = 0;
  private silenceMs = 0;
  private state: VoiceState = 'off';
  private handlers: VoiceHandlers | null = null;
  private keyHandler: ((e: KeyboardEvent) => void) | null = null;
  private toggling = false;

  bind(handlers: VoiceHandlers | null) {
    this.handlers = handlers;
    if (handlers && !this.keyHandler) {
      // Ctrl+D 全局开关（capture：在 textarea 里打字时也要能触发）
      this.keyHandler = (e) => {
        if (e.ctrlKey && !e.altKey && !e.metaKey && (e.key === 'd' || e.key === 'D')) {
          e.preventDefault();
          e.stopPropagation();
          void this.toggle();
        }
      };
      window.addEventListener('keydown', this.keyHandler, true);
    }
    if (!handlers && this.keyHandler) {
      window.removeEventListener('keydown', this.keyHandler, true);
      this.keyHandler = null;
    }
  }

  getState() {
    return this.state;
  }

  private setState(s: VoiceState) {
    this.state = s;
    this.handlers?.onState(s);
  }

  async toggle() {
    if (this.toggling) return;
    this.toggling = true;
    try {
      if (this.state === 'off') await this.start();
      else await this.stop(true);
    } finally {
      this.toggling = false;
    }
  }

  private async start() {
    if (this.state !== 'off') return;
    try {
      this.stream = await navigator.mediaDevices.getUserMedia({
        audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true },
      });
    } catch {
      this.handlers?.onError('拿不到麦克风：请在系统设置里允许 Real 使用麦克风');
      return;
    }
    const Ctx = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
    this.ctx = new Ctx();
    const src = this.ctx.createMediaStreamSource(this.stream);
    const proc = this.ctx.createScriptProcessor(4096, 1, 1);
    this.chunks = [];
    this.totalFrames = 0;
    this.silenceMs = 0;
    proc.onaudioprocess = (ev) => {
      if (this.state !== 'listening') return;
      const input = ev.inputBuffer.getChannelData(0);
      const out = downsample(input, this.ctx?.sampleRate ?? 48000, SAMPLE_RATE);
      let peak = 0;
      for (let i = 0; i < out.length; i++) peak = Math.max(peak, Math.abs(out[i]));
      if (peak * 32767 < SILENCE_RMS) this.silenceMs += (out.length / SAMPLE_RATE) * 1000;
      else this.silenceMs = 0;
      this.chunks.push(out);
      this.totalFrames += out.length;
      const ms = (this.totalFrames / SAMPLE_RATE) * 1000;
      if ((this.silenceMs >= SILENCE_MS && ms >= MIN_MS) || ms >= MAX_MS) void this.stop(true);
    };
    src.connect(proc);
    proc.connect(this.ctx.destination);
    this.processor = proc;
    this.setState('listening');
  }

  async stop(recognize: boolean) {
    if (this.state === 'off') return;
    const wasListening = this.state === 'listening';
    this.setState('processing');
    if (this.processor) {
      this.processor.onaudioprocess = null;
      this.processor.disconnect();
    }
    this.stream?.getTracks().forEach((t) => t.stop());
    void this.ctx?.close();
    this.processor = null;
    this.stream = null;
    this.ctx = null;
    const frames = this.totalFrames;
    const chunks = this.chunks;
    this.chunks = [];
    this.totalFrames = 0;
    this.silenceMs = 0;
    const ms = (frames / SAMPLE_RATE) * 1000;
    if (!recognize || !wasListening || ms < MIN_MS || chunks.length === 0) {
      this.setState('off');
      return;
    }
    try {
      const wav = encodeWav(chunks, frames);
      // 语言提示：中文系统直接给 zh —— 省掉 whisper 语种检测那一段（实测 3s 音频 3.8s → 2.0s）；
      // 非中文系统不给，走自动检测。
      const uiLang = (typeof navigator !== 'undefined' ? navigator.language || '' : '').toLowerCase();
      const language = uiLang.startsWith('zh') ? 'zh' : undefined;
      const text = (await invoke<string>('voice_transcribe', {
        audioB64: bytesToB64(wav),
        language,
      })).trim();
      if (text) this.handlers?.onTranscript(text);
      else this.handlers?.onError('没听清，再试一次');
    } catch (e) {
      this.handlers?.onError(e instanceof Error ? e.message : String(e));
    } finally {
      this.setState('off');
    }
  }
}

export const voiceEngine = new VoiceEngine();
