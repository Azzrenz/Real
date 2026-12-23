// 语音确认态的意图判断：本地 bge-m3（8082）语义相似度，替代死板正则。
// 三类意图：confirm 发送 / supplement 补充 / cancel 取消。服务不可用回退关键词。

type Intent = 'confirm' | 'supplement' | 'cancel';

const EMBED_URL = 'http://127.0.0.1:8082/v1/embeddings';
const PROTOTYPES: { intent: Intent; text: string }[] = [
  { intent: 'confirm', text: '确认发送' },
  { intent: 'supplement', text: '继续补充内容' },
  { intent: 'cancel', text: '取消不发了' },
];

let protoVecs: number[][] | null = null;

function cosine(a: number[], b: number[]): number {
  let dot = 0;
  let na = 0;
  let nb = 0;
  for (let i = 0; i < a.length; i += 1) {
    dot += a[i] * b[i];
    na += a[i] * a[i];
    nb += b[i] * b[i];
  }
  return dot / (Math.sqrt(na) * Math.sqrt(nb) || 1);
}

async function embed(texts: string[]): Promise<number[][]> {
  const res = await fetch(EMBED_URL, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ model: 'bge-m3', input: texts }),
  });
  if (!res.ok) throw new Error(`embed ${res.status}`);
  const data = (await res.json()) as { data: { embedding: number[] }[] };
  return data.data.map((d) => d.embedding);
}

function fallback(text: string): Intent {
  if (/补充|再加|追加|继续说|还要|另外/.test(text)) return 'supplement';
  if (/取消|算了|不发了|不要了|撤销|放弃/.test(text)) return 'cancel';
  if (/确认|发送|发吧|好的|确定|对|是|嗯|行|ok|发出去/.test(text)) return 'confirm';
  return 'supplement';
}

/** 判断一句语音在确认态里属于哪种意图。语义优先，关键词兜底。 */
export async function classifyIntent(text: string): Promise<Intent> {
  const clean = text.trim();
  if (!clean) return 'supplement';
  // 用户明确说「确认补充」= 补充：带补充字样时优先，避免语义把「确认补充」判成确认
  if (/补充|再加|追加|还要|另外/.test(clean)) return 'supplement';
  try {
    if (!protoVecs) protoVecs = await embed(PROTOTYPES.map((p) => p.text));
    const [vec] = await embed([clean]);
    let best: Intent = 'confirm';
    let bestScore = -1;
    PROTOTYPES.forEach((p, i) => {
      const score = cosine(vec, protoVecs![i]);
      if (score > bestScore) {
        bestScore = score;
        best = p.intent;
      }
    });
    return best;
  } catch {
    return fallback(clean);
  }
}
