// 语音播报：优先调本地 CosyVoice TTS 服务（8948），失败退回浏览器 speechSynthesis。
// 播报期间静音麦克风采集，避免自己的声音被识别成新指令而死循环。
import { voiceEngine } from './voice';

const TTS_URL = 'http://127.0.0.1:8948/tts';
let audio: HTMLAudioElement | null = null;
let ttsDown = false;
let muteTimer: ReturnType<typeof setTimeout> | undefined;

function muteWake() {
  voiceEngine.setMuted(true);
  if (muteTimer) clearTimeout(muteTimer);
}
function unmuteWake() {
  // 回声尾音：播报完再等 150ms 解除静音
  if (muteTimer) clearTimeout(muteTimer);
  muteTimer = setTimeout(() => voiceEngine.setMuted(false), 150);
}

function speakSystem(text: string): void {
  if (typeof speechSynthesis === 'undefined') {
    unmuteWake();
    return;
  }
  try {
    speechSynthesis.cancel();
    const u = new SpeechSynthesisUtterance(text);
    const v = speechSynthesis.getVoices().find((x) => /^zh/i.test(x.lang));
    if (v) u.voice = v;
    u.lang = 'zh-CN';
    u.onend = () => unmuteWake();
    u.onerror = () => unmuteWake();
    speechSynthesis.speak(u);
  } catch {
    unmuteWake();
  }
}

export function speak(text: string): void {
  if (!text) return;
  muteWake();
  if (ttsDown) {
    speakSystem(text);
    return;
  }
  try {
    if (audio) {
      audio.pause();
      audio = null;
    }
    fetch(TTS_URL, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ text, speed: 1.0 }),
    })
      .then((r) => {
        if (!r.ok) throw new Error(`tts ${r.status}`);
        return r.blob();
      })
      .then((blob) => {
        const url = URL.createObjectURL(blob);
        audio = new Audio(url);
        audio.onended = () => {
          URL.revokeObjectURL(url);
          unmuteWake();
        };
        audio.onerror = () => {
          URL.revokeObjectURL(url);
          unmuteWake();
        };
        return audio.play();
      })
      .catch(() => {
        ttsDown = true;
        speakSystem(text);
      });
  } catch {
    speakSystem(text);
  }
}
