
import type { ChatNode, Round, SessionChat } from '../types';

export const EMPTY_SESSION: SessionChat = { rounds: [], live: null };


let THINK_ID = 0;
export function nextThinkId(): number {
  THINK_ID += 1;
  return THINK_ID;
}

let NARR_ID = 0;
export function nextNarrationId(): number {
  NARR_ID += 1;
  return NARR_ID;
}

let BUBBLE_ID = 0;
export function nextBubbleId(): number {
  BUBBLE_ID += 1;
  return BUBBLE_ID;
}

let EVO_ID = 0;
export function nextEvoId(): number {
  EVO_ID += 1;
  return EVO_ID;
}

export function emptyRound(seq: number, ts?: string): Round {
  return {
    seq,
    startedAt: ts ?? new Date().toISOString(),
    status: 'running',
    nodes: [],
    answer: '',
    metrics: {},
    usage: [],
    totals: {},
  };
}

export function finalizeNodes(nodes: ChatNode[], toolStatus: 'success' | 'error' | 'cancelled'): ChatNode[] {
  const out: ChatNode[] = [];
  for (const n of nodes) {
    if (n.type === 'tool' && n.status === 'running') {
      out.push({ ...n, status: toolStatus });
      continue;
    }
    if (n.type === 'think' && n.status === 'thinking') {
      if ((n.body ?? '').trim() || n.lazy) out.push({ ...n, status: 'done' });
      continue;
    }
    out.push(n);
  }
  return out;
}

export function trimTrailingAnswer(nodes: ChatNode[], answer: string): ChatNode[] {
  // 收尾时把「流式回答被当成过程旁白」的那几段从过程节点里摘掉：
  // 答案下面已经有正式回答块，过程展开后不能再出现同一份 Markdown（之前 lastNarration
  // 以「本轮…」开头，cutNorm=0 被 `cutNorm >= 8` 跳过 → 整段回答留在过程里，展开即重复）。
  // 规则：从末尾连续旁白往前看——
  //   · 整段（去空白后）就是回答的子串 → 整条删；
  //   · 含回答开头标记 → 从标记处切掉，保留前面的过程句；标记在开头 → 整条删；
  //   · 以回答尾部收尾 → 同样切掉；否则停止（这条是真正的过程旁白）。
  if (!answer) return nodes;
  const normAnswer = answer.replace(/\s+/g, '');
  if (!normAnswer) return nodes;
  const out = nodes.slice();
  const headMarker = normAnswer.slice(0, 24);
  for (let i = out.length - 1; i >= 0; i--) {
    const n = out[i];
    if (n.type !== 'narration') break;
    const text = n.text;
    const idxMap: number[] = [];
    let buf = '';
    for (let j = 0; j < text.length; j++) {
      if (/\s/.test(text[j])) continue;
      buf += text[j];
      idxMap.push(j);
    }
    if (!buf) {
      out.splice(i, 1);
      continue;
    }
    if (buf.length >= 2 && normAnswer.includes(buf)) {
      out.splice(i, 1);
      continue;
    }
    let cutNorm = -1;
    if (headMarker.length >= 12) {
      const q = buf.indexOf(headMarker);
      if (q >= 0) cutNorm = q;
    }
    if (cutNorm < 0) {
      // 旁白以回答的一段结尾（回答从更早节点开始、后面只补了个尾巴）
      let k = Math.min(buf.length, normAnswer.length);
      while (k >= 24 && !buf.endsWith(normAnswer.slice(normAnswer.length - k))) k--;
      if (k >= 24) cutNorm = buf.length - k;
    }
    if (cutNorm < 0) break;
    if (cutNorm === 0) {
      out.splice(i, 1);
      continue;
    }
    const startOrig = idxMap[cutNorm] ?? text.length;
    const lead = text.slice(0, startOrig).trimEnd();
    if (lead) out[i] = { ...n, text: lead };
    else out.splice(i, 1);
    break;
  }
  return out;
}
