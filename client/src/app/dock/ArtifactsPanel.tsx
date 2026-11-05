import { useEffect, useMemo, useState } from 'react';
import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { useT } from '../../shared/i18n';
import { useDockSync, type ChangedFile } from './changedFiles';
import { FileIcon } from '../../shared/ui/FileIcon';

const KIND_ORDER = ['图片', '网页', '文档', '表格', '数据', 'PDF', '演示', '源码', '文本'] as const;

type Kind = (typeof KIND_ORDER)[number];

const EXT_KIND: Record<string, Kind> = {
  html: '网页', htm: '网页',
  md: '文档', doc: '文档', docx: '文档', odt: '文档', rtf: '文档',
  csv: '表格', tsv: '表格', xls: '表格', xlsx: '表格', ods: '表格',
  json: '数据', jsonl: '数据', yaml: '数据', yml: '数据', toml: '数据', xml: '数据',
  png: '图片', jpg: '图片', jpeg: '图片', gif: '图片', webp: '图片', svg: '图片', bmp: '图片', ico: '图片',
  pdf: 'PDF',
  ppt: '演示', pptx: '演示', odp: '演示',
  rs: '源码', ts: '源码', tsx: '源码', js: '源码', jsx: '源码', mjs: '源码', cjs: '源码',
  vue: '源码', svelte: '源码', py: '源码', go: '源码', java: '源码', c: '源码', h: '源码',
  cpp: '源码', hpp: '源码', cs: '源码', rb: '源码', php: '源码', swift: '源码', kt: '源码',
  sql: '源码', sh: '源码', bat: '源码', ps1: '源码', css: '源码', scss: '源码', less: '源码',
};

const IMG_EXT = new Set(['png', 'jpg', 'jpeg', 'gif', 'webp', 'svg', 'bmp', 'ico']);

/** First screen shows this many cards; the rest stay behind one button -- the tab answers
 *  "what did this produce", and an endless grid turns into a file manager. */
const CAP = 36;
/** Past this age a file counts as settled: it folds into the "earlier" line and renders dimmed. */
const COLD_MS = 6 * 60 * 60 * 1000;

type TFn = ReturnType<typeof useT>;

function extOf(p: string): string {
  const i = p.lastIndexOf('.');
  return i < 0 ? '' : p.slice(i + 1).toLowerCase();
}

function kindOf(path: string): Kind {
  return EXT_KIND[extOf(path)] ?? '文本';
}

function isImage(p: string): boolean {
  return IMG_EXT.has(extOf(p));
}

function relTo(p: string, root: string): string {
  if (!root) return p;
  const a = p.replace(/[\\/]+/g, '/');
  const b = root.replace(/[\\/]+/g, '/').replace(/\/+$/, '');
  if (b && a.toLowerCase().startsWith(`${b.toLowerCase()}/`)) return a.slice(b.length + 1);
  return p;
}

function ageOf(at: string | undefined, now: number): number | null {
  if (!at) return null;
  const t = Date.parse(at);
  if (Number.isNaN(t)) return null;
  return Math.max(0, now - t);
}

function agoText(ms: number | null, t: TFn): string {
  if (ms === null) return '';
  const min = Math.floor(ms / 60000);
  if (min < 1) return t('刚刚');
  if (min < 60) return t('{n} 分钟前', { n: min });
  const h = Math.floor(min / 60);
  if (h < 24) return t('{n} 小时前', { n: h });
  return t('{n} 天前', { n: Math.floor(h / 24) });
}

function isCold(f: ChangedFile, now: number): boolean {
  const ms = ageOf(f.at, now);
  return ms !== null && ms > COLD_MS;
}

/** Asset URL for a local file; outside the shell (browser preview) just skip the thumb. */
function assetOf(path: string): string | null {
  try {
    return convertFileSrc(path);
  } catch {
    return null;
  }
}

export function ArtifactsPanel({ onOpen }: { onOpen: (path: string) => void }) {
  const t = useT();
  const sync = useDockSync();
  const [root, setRoot] = useState('');
  const [now, setNow] = useState(() => Date.now());
  /** '' = 全部；其余按类过滤 */
  const [kind, setKind] = useState<Kind | ''>('');
  const [showAll, setShowAll] = useState(false);
  const [openCold, setOpenCold] = useState(false);
  const [seen, setSeen] = useState<Record<string, boolean>>({});

  useEffect(() => {
    let alive = true;
    invoke<string>('workspace_root')
      .then((r) => {
        if (alive) setRoot(r);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, []);

  // 时间要自己走：面板开着不动时，"刚刚"会永远停在刚刚，冷档也永远进不去。
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 60_000);
    return () => clearInterval(id);
  }, []);

  // 产物回答的是"这次产出了什么能看/能交付的东西"。源码改动有专门的入口
  // （文件树 / 本轮改动），混在这里只会把图片、文档这些真正的产物挤下去。
  const files = useMemo(
    () => (sync?.files ?? []).filter((f) => kindOf(f.path) !== '源码'),
    [sync],
  );

  const counts = useMemo(() => {
    const m = new Map<Kind, number>();
    for (const f of files) {
      const k = kindOf(f.path);
      m.set(k, (m.get(k) ?? 0) + 1);
    }
    return m;
  }, [files]);

  const visible = useMemo(() => {
    const base = files.filter((f) => (kind ? kindOf(f.path) === kind : true));
    return openCold ? base : base.filter((f) => !isCold(f, now));
  }, [files, kind, openCold, now]);

  const coldCount = useMemo(
    () => files.filter((f) => isCold(f, now) && (kind ? kindOf(f.path) === kind : true)).length,
    [files, kind, now],
  );

  const newest = useMemo(() => {
    for (const f of files) {
      const ms = ageOf(f.at, now);
      if (ms !== null) return ms;
    }
    return null;
  }, [files, now]);

  const open = (f: ChangedFile) => {
    setSeen((p) => (p[f.path] ? p : { ...p, [f.path]: true }));
    onOpen(f.path);
  };

  if (!sync) return <p className="dock-msg">{t('读取中…')}</p>;
  if (files.length === 0) return <p className="dock-msg">{t('本次任务还没有产出文件')}</p>;

  const shown = showAll ? visible : visible.slice(0, CAP);
  const rest = visible.length - shown.length;

  return (
    <div className="art-root">
      <div className="art-summary">
        <span className="art-total">
          {t('共 {n} 个文件 · {m} 类', { n: files.length, m: counts.size })}
        </span>
        {newest !== null && (
          <span className="art-kind">{t('最近产出 {ago}', { ago: agoText(newest, t) })}</span>
        )}
      </div>

      {/* 分类筛选：比"按类分节"省纵向空间，也让"只看图片"一步到位 */}
      <div className="art-chips" role="group" aria-label={t('按类型筛选')}>
        <button
          type="button"
          className={`art-chip${kind === '' ? ' on' : ''}`}
          onClick={() => setKind('')}
        >
          {t('全部')} <span className="art-chip-n">{files.length}</span>
        </button>
        {KIND_ORDER.filter((k) => counts.has(k)).map((k) => (
          <button
            key={k}
            type="button"
            className={`art-chip${kind === k ? ' on' : ''}`}
            onClick={() => setKind(kind === k ? '' : k)}
          >
            {t(k)} <span className="art-chip-n">{counts.get(k)}</span>
          </button>
        ))}
      </div>

      <div className="art-cards">
        {shown.map((f) => {
          const url = isImage(f.path) ? assetOf(f.path) : null;
          return (
            <button
              type="button"
              key={f.path}
              className={
                'acard' +
                (isCold(f, now) ? ' acard--cold' : '') +
                (seen[f.path] ? ' acard--seen' : '')
              }
              onClick={() => open(f)}
              title={`${f.path}\n${relTo(f.path, root)}`}
            >
              {url && <img className="acard-thumb" src={url} alt={f.name} loading="lazy" />}
              <span className="acard-body">
                {!url && <FileIcon path={f.path} size={18} />}
                <span className="acard-text">
                  <span className="acard-name">{f.name}</span>
                  <span className="acard-meta">
                    {t(kindOf(f.path))}
                    {ageOf(f.at, now) !== null && ` · ${agoText(ageOf(f.at, now), t)}`}
                  </span>
                </span>
              </span>
            </button>
          );
        })}
      </div>

      {rest > 0 && (
        <button type="button" className="art-more" onClick={() => setShowAll(true)}>
          {t('还有 {n} 个', { n: rest })}
        </button>
      )}
      {showAll && visible.length > CAP && (
        <button type="button" className="art-more" onClick={() => setShowAll(false)}>
          {t('收起')}
        </button>
      )}

      {coldCount > 0 && (
        <button type="button" className="art-more" onClick={() => setOpenCold((v) => !v)}>
          {openCold ? t('收起更早的 {n} 个', { n: coldCount }) : t('更早的 {n} 个', { n: coldCount })}
        </button>
      )}
    </div>
  );
}
