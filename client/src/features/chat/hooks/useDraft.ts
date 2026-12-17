import { useEffect, useRef } from 'react';
import type { Attachment } from '../lib/attachments';

// 草稿持久化：输入框里的文字、附件（含大图 dataUrl）和已选技能，切换会话 / 切到
// 别的页面 / 前端热更新（HMR）/ 刷新页面都不丢。
//
// 双写策略：
// - localStorage：每次输入**同步**写文字和技能（以及体积较小的附件），热更新/重启
//   的第一帧就能拿回来；
// - IndexedDB：存完整草稿（大附件 dataURL 动辄几 MB，localStorage 的 5MB 配额一写
//   就抛异常，旧实现就是在这里把图甚至整条草稿一起丢掉的）。附件变化时立即落
//   IDB，纯文字输入 180ms 防抖合批。
// 读取时把两边按时间戳合并：文字取新的、附件取有的。

const DRAFT_KEY = 'real-drafts';
const DRAFT_KEEP = 20;
/** 单条草稿附件总字符数超过它就不写 localStorage（只留文字），完整内容走 IDB。 */
const LOCAL_ATT_BUDGET = 180_000;
/** localStorage 里所有草稿的总大小上限，超出时先剥掉旧草稿的附件。 */
const LOCAL_TOTAL_BUDGET = 1_500_000;
const IDB_NAME = 'real-drafts-db';
const IDB_STORE = 'drafts';
const IDB_DEBOUNCE_MS = 180;

/** 起始页（还没有会话）的草稿键。 */
export const START_DRAFT_ID = '__start__';

export interface Draft {
  text: string;
  atts: Attachment[];
  ts: number;
  /** 起始页 / 输入框已挂的技能（会话输入框的技能另有全局持久化）。 */
  skills?: string[];
}

const mem = new Map<string, Draft>();
const lastIdbAttsKey = new Map<string, string>();

function attsKey(atts: Attachment[]): string {
  return atts.map((a) => `${a.id}:${a.name}:${a.size}:${a.dataUrl?.length ?? 0}`).join('|');
}

function readAllLocal(): Record<string, Draft> {
  try {
    const parsed = JSON.parse(localStorage.getItem(DRAFT_KEY) ?? '{}') as unknown;
    if (!parsed || typeof parsed !== 'object') return {};
    return parsed as Record<string, Draft>;
  } catch {
    return {};
  }
}

function attsSize(atts: Attachment[]): number {
  let n = 0;
  for (const a of atts) n += a.dataUrl?.length ?? 0;
  return n;
}

/** 写进 localStorage 的轻量副本：附件太大就只留文字，完整附件在 IDB。 */
function toLocalDraft(d: Draft): Record<string, unknown> {
  const atts = attsSize(d.atts) > LOCAL_ATT_BUDGET ? [] : d.atts;
  const out: Record<string, unknown> = { text: d.text, atts, ts: d.ts };
  if (d.skills && d.skills.length > 0) out.skills = d.skills;
  return out;
}

function saveAllLocal(all: Map<string, Draft>): void {
  const entries = [...all.entries()]
    .sort((a, b) => (b[1].ts ?? 0) - (a[1].ts ?? 0))
    .slice(0, DRAFT_KEEP);
  const write = (rows: Array<[string, Draft]>) => {
    const obj: Record<string, unknown> = {};
    for (const [sid, d] of rows) obj[sid] = toLocalDraft(d);
    localStorage.setItem(DRAFT_KEY, JSON.stringify(obj));
  };
  try {
    const rows = entries.map(([sid, d]) => [sid, { ...d }] as [string, Draft]);
    let text = JSON.stringify(Object.fromEntries(rows.map(([sid, d]) => [sid, toLocalDraft(d)])));
    if (text.length > LOCAL_TOTAL_BUDGET) {
      // 总量太大：从最旧的开始剥附件，再不行只留文字。
      for (let i = rows.length - 1; i >= 0 && text.length > LOCAL_TOTAL_BUDGET; i--) {
        const d = rows[i][1];
        if (d.atts.length > 0) {
          rows[i] = [rows[i][0], { ...d, atts: [] }];
          text = JSON.stringify(Object.fromEntries(rows.map(([sid, x]) => [sid, toLocalDraft(x)])));
        }
      }
      for (let i = rows.length - 1; i >= 0 && text.length > LOCAL_TOTAL_BUDGET; i--) {
        rows[i] = [rows[i][0], { ...rows[i][1], atts: [], skills: undefined }];
        text = JSON.stringify(Object.fromEntries(rows.map(([sid, x]) => [sid, toLocalDraft(x)])));
      }
    }
    write(rows);
  } catch {
    // 配额仍不够：至少把当前全量里最新一条的文字保住，别让用户白打。
    try {
      const newest = entries[0];
      if (newest) {
        const obj: Record<string, unknown> = {};
        obj[newest[0]] = { text: newest[1].text, atts: [], ts: newest[1].ts, ...(newest[1].skills?.length ? { skills: newest[1].skills } : {}) };
        localStorage.setItem(DRAFT_KEY, JSON.stringify(obj));
      }
    } catch {
      /* 存储不可用（隐私模式等）时退化为纯内存 */
    }
  }
}

/* ---------- IndexedDB ---------- */

let dbPromise: Promise<IDBDatabase | null> | null = null;

function openDb(): Promise<IDBDatabase | null> {
  if (dbPromise) return dbPromise;
  dbPromise = new Promise((resolve) => {
    try {
      if (typeof indexedDB === 'undefined') {
        resolve(null);
        return;
      }
      const req = indexedDB.open(IDB_NAME, 1);
      req.onupgradeneeded = () => {
        const db = req.result;
        if (!db.objectStoreNames.contains(IDB_STORE)) db.createObjectStore(IDB_STORE);
      };
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => resolve(null);
      req.onblocked = () => resolve(null);
    } catch {
      resolve(null);
    }
  });
  return dbPromise;
}

async function idbPut(entries: Array<[string, Draft]>): Promise<void> {
  if (entries.length === 0) return;
  const db = await openDb();
  if (!db) return;
  await new Promise<void>((resolve) => {
    try {
      const tx = db.transaction(IDB_STORE, 'readwrite');
      const store = tx.objectStore(IDB_STORE);
      for (const [sid, d] of entries) store.put(d, sid);
      tx.oncomplete = () => resolve();
      tx.onerror = () => resolve();
      tx.onabort = () => resolve();
    } catch {
      resolve();
    }
  });
}

async function idbGet(sid: string): Promise<Draft | null> {
  const db = await openDb();
  if (!db) return null;
  return new Promise((resolve) => {
    try {
      const tx = db.transaction(IDB_STORE, 'readonly');
      const req = tx.objectStore(IDB_STORE).get(sid);
      req.onsuccess = () => resolve((req.result as Draft | undefined) ?? null);
      req.onerror = () => resolve(null);
    } catch {
      resolve(null);
    }
  });
}

async function idbDelete(sid: string): Promise<void> {
  const db = await openDb();
  if (!db) return;
  await new Promise<void>((resolve) => {
    try {
      const tx = db.transaction(IDB_STORE, 'readwrite');
      tx.objectStore(IDB_STORE).delete(sid);
      tx.oncomplete = () => resolve();
      tx.onerror = () => resolve();
      tx.onabort = () => resolve();
    } catch {
      resolve();
    }
  });
}

const pendingIdb = new Map<string, Draft>();
let idbTimer: ReturnType<typeof setTimeout> | null = null;

function flushIdb(): void {
  if (idbTimer) {
    clearTimeout(idbTimer);
    idbTimer = null;
  }
  if (pendingIdb.size === 0) return;
  const batch = [...pendingIdb.entries()];
  pendingIdb.clear();
  void idbPut(batch);
}

function scheduleIdb(sid: string, draft: Draft, immediate: boolean): void {
  pendingIdb.set(sid, draft);
  if (immediate) {
    flushIdb();
    return;
  }
  if (!idbTimer) idbTimer = setTimeout(flushIdb, IDB_DEBOUNCE_MS);
}

/* ---------- 对外 API ---------- */

/** 同步读本地副本（可能只有文字，大附件要等 loadDraft 异步补齐）。 */
export function readDraft(sid: string): Draft | null {
  const m = mem.get(sid);
  if (m) return m;
  const d = readAllLocal()[sid];
  if (!d || typeof d !== 'object') return null;
  return {
    text: typeof d.text === 'string' ? d.text : '',
    atts: Array.isArray(d.atts) ? (d.atts as Attachment[]) : [],
    ts: typeof d.ts === 'number' ? d.ts : 0,
    skills: Array.isArray(d.skills) ? (d.skills as string[]) : undefined,
  };
}

/** 完整读取：合并 localStorage 与 IndexedDB，文字取新的、附件取存在的那份。 */
export async function loadDraft(sid: string): Promise<Draft | null> {
  const local = readDraft(sid);
  const idb = await idbGet(sid);
  if (!local && !idb) return null;
  if (local && !idb) return local;
  if (!local && idb) {
    const fixed: Draft = {
      text: typeof idb.text === 'string' ? idb.text : '',
      atts: Array.isArray(idb.atts) ? idb.atts : [],
      ts: typeof idb.ts === 'number' ? idb.ts : 0,
      skills: Array.isArray(idb.skills) ? idb.skills : undefined,
    };
    mem.set(sid, fixed);
    return fixed;
  }
  const l = local as Draft;
  const r = idb as Draft;
  const localNewer = (l.ts ?? 0) >= (r.ts ?? 0);
  const merged: Draft = {
    text: localNewer ? l.text : (typeof r.text === 'string' ? r.text : l.text),
    atts: l.atts.length > 0 && (localNewer || !Array.isArray(r.atts) || r.atts.length === 0)
      ? l.atts
      : (Array.isArray(r.atts) ? r.atts : l.atts),
    ts: Math.max(l.ts ?? 0, r.ts ?? 0),
    skills: localNewer ? (l.skills ?? r.skills) : (r.skills ?? l.skills),
  };
  mem.set(sid, merged);
  return merged;
}

export function clearDraft(sid: string): void {
  mem.delete(sid);
  lastIdbAttsKey.delete(sid);
  pendingIdb.delete(sid);
  const all = readAllLocal();
  if (all[sid]) {
    delete all[sid];
    const map = new Map<string, Draft>(Object.entries(all));
    saveAllLocal(map);
  }
  void idbDelete(sid);
}

/** 立即落草稿（同步 localStorage + 触发 IDB）。空内容等于清除。 */
export function writeDraft(sid: string, text: string, atts: Attachment[], skills?: string[], forceIdb = false): void {
  if (!text.trim() && atts.length === 0 && !(skills && skills.length > 0)) {
    clearDraft(sid);
    return;
  }
  const cleanSkills = skills && skills.length > 0 ? skills : undefined;
  const draft: Draft = { text, atts, ts: Date.now(), ...(cleanSkills ? { skills: cleanSkills } : {}) };
  mem.set(sid, draft);
  const all = readAllLocal();
  const map = new Map<string, Draft>(Object.entries(all));
  // 清理旧格式里可能撑爆配额的巨草稿条目（只剥本函数负责之外的旧数据）。
  map.set(sid, draft);
  saveAllLocal(map);
  const key = attsKey(atts);
  const immediate = forceIdb || lastIdbAttsKey.get(sid) !== key;
  lastIdbAttsKey.set(sid, key);
  scheduleIdb(sid, draft, immediate);
}

/** 把还没落盘的 IDB 写入立刻发出去（卸载 / 热更新 / 页面隐藏时用）。 */
export function flushDrafts(): void {
  flushIdb();
}

/**
 * 输入框草稿自动保存。`sessionId` 传 null 表示当前 state 还属于上一个会话、先别写，
 * 避免切换会话的同一帧把旧会话文字写进新会话。
 */
export function useDraftSaver(
  sessionId: string | null,
  input: string,
  attachments: Attachment[],
  skills?: string[],
): void {
  const latest = useRef({ text: input, atts: attachments, skills });
  latest.current = { text: input, atts: attachments, skills };
  const key = attsKey(attachments);
  const prevKeyRef = useRef<string | null>(null);

  useEffect(() => {
    if (!sessionId) return;
    const attsChanged = prevKeyRef.current !== null && prevKeyRef.current !== key;
    prevKeyRef.current = key;
    writeDraft(sessionId, input, attachments, skills, attsChanged);
  }, [sessionId, input, attachments, key, skills]);

  useEffect(() => {
    if (!sessionId) return;
    const flush = () => {
      const { text, atts, skills: sk } = latest.current;
      if (text.trim() || atts.length > 0 || (sk && sk.length > 0)) {
        writeDraft(sessionId, text, atts, sk, true);
      }
    };
    const onVis = () => {
      if (document.visibilityState === 'hidden') flush();
    };
    window.addEventListener('pagehide', flush);
    document.addEventListener('visibilitychange', onVis);
    return () => {
      window.removeEventListener('pagehide', flush);
      document.removeEventListener('visibilitychange', onVis);
      flush();
      flushIdb();
    };
  }, [sessionId]);
}
