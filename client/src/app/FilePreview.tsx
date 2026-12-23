import { lazy, Suspense, useCallback, useEffect, useRef, useState } from 'react';
import type { RefObject } from 'react';
import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { handleProseClick, renderMarkdown } from '../shared/lib/markdown';
import { revealInFolder } from '../shared/lib/openExternal';
import { Icon } from '../shared/ui/icons';
import { t, useT } from '../shared/i18n';
import { useSettings } from '../features/settings/store/settingsStore';
import { usePreviewView } from '../shared/ui/previewView';
import { useFileActionsMenu } from '../shared/ui/FileActionsMenu';
import './file-preview.css';

const MonacoEditor = lazy(() => import('@monaco-editor/react'));

const MONACO_LANG_BY_EXT: Record<string, string> = {
  py: 'python', ts: 'typescript', tsx: 'typescript', js: 'javascript', jsx: 'javascript',
  mjs: 'javascript', cjs: 'javascript', sh: 'shell', bash: 'shell', zsh: 'shell',
  json: 'json', css: 'css', scss: 'scss', less: 'less',
  html: 'html', htm: 'html', xml: 'xml', svg: 'xml',
  rs: 'rust', toml: 'ini', yml: 'yaml', yaml: 'yaml', sql: 'sql',
  go: 'go', java: 'java', c: 'c', cpp: 'cpp',
  md: 'markdown', markdown: 'markdown',
};

type Kind = 'markdown' | 'html' | 'pdf' | 'image' | 'video' | 'audio' | 'code' | 'text';

/** 媒体一律交给 Tauri 的 asset 协议**流式**播放：`read_preview_bytes` 是 `fs::read` 全量读，
 *  一个几百 MB 的成片会同时撑爆 Rust 侧内存、IPC 通道和 JS 堆（`number[]` 序列化还要再胖几倍）。
 *  走 asset 相当于把磁盘文件直接交给 webview，按需取 range，零拷贝。 */
const VIDEO_EXT = ['mp4', 'webm', 'mov', 'm4v', 'mkv', 'avi', 'ogv'];
const AUDIO_EXT = ['mp3', 'wav', 'm4a', 'aac', 'ogg', 'flac', 'opus'];

const MIME_BY_EXT: Record<string, string> = {
  html: 'text/html', htm: 'text/html',
  pdf: 'application/pdf',
  png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg',
  gif: 'image/gif', webp: 'image/webp', svg: 'image/svg+xml', bmp: 'image/bmp',
};

function extOf(path: string): string {
  return path.split('.').pop()?.toLowerCase() ?? '';
}

/** 供菜单与独立窗口判断文件类别（「⋯」菜单按它显隐条目）。 */
export function kindOf(path: string): Kind {
  const ext = path.split('.').pop()?.toLowerCase() ?? '';
  if (ext === 'md' || ext === 'markdown') return 'markdown';
  if (ext === 'html' || ext === 'htm') return 'html';
  if (ext === 'pdf') return 'pdf';
  if (['png', 'jpg', 'jpeg', 'gif', 'webp', 'svg', 'bmp'].includes(ext)) return 'image';
  if (VIDEO_EXT.includes(ext)) return 'video';
  if (AUDIO_EXT.includes(ext)) return 'audio';
  if (MONACO_LANG_BY_EXT[ext]) return 'code';
  return 'text';
}

function MonacoView({ path, source }: { path: string; source: string }) {
  const theme = useSettings((s) => s.theme);
  const [draft, setDraft] = useState(source);
  const [saved, setSaved] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const dirty = draft !== source;
  const ext = path.split('.').pop()?.toLowerCase() ?? '';

  useEffect(() => {
    setDraft(source);
    setSaved(false);
    setErr(null);
  }, [source, path]);

  const save = () => {
    void invoke('write_preview_text', { path, content: draft })
      .then(() => {
        setSaved(true);
        window.setTimeout(() => setSaved(false), 2000);
      })
      .catch((e) => setErr(String(e)));
  };

  const saveRef = useRef(save);
  useEffect(() => {
    saveRef.current = save;
  });

  return (
    <div className="fp-editor">
      <div className="fp-editor-bar">
        {err ? (
          <span className="fp-editor-err">{err}</span>
        ) : (
          <span className="fp-editor-state">
            {dirty ? t('未保存') : saved ? t('已保存') : ''}
          </span>
        )}
        <button
          type="button"
          className={`fp-editor-save${saved ? ' on' : ''}`}
          onClick={save}
          disabled={!dirty}
          title={t('保存')}
          aria-label={t('保存')}
        >
          <Icon name="check" size={13} />
        </button>
      </div>
      <Suspense fallback={<p className="fp-msg">{t('加载编辑器…')}</p>}>
        <MonacoEditor
          height="100%"
          language={MONACO_LANG_BY_EXT[ext] ?? 'plaintext'}
          value={draft}
          onChange={(v) => setDraft(v ?? '')}
          theme={theme === 'dark' ? 'vs-dark' : 'vs'}
          options={{
            fontSize: 13,
            fontFamily: "'JetBrains Mono','Cascadia Mono','Consolas',monospace",
            lineNumbers: 'on',
            minimap: { enabled: false },
            scrollBeyondLastLine: false,
            wordWrap: 'off',
            tabSize: 2,
            renderLineHighlight: 'all',
            smoothScrolling: true,
            padding: { top: 10, bottom: 10 },
          }}

          onMount={(ed, monaco) => {
            ed.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS, () => saveRef.current());
          }}
        />
      </Suspense>
    </div>
  );
}

export function FilePreview({
  path,
  onOpenPath,
  chat,
}: {
  path: string;

  onOpenPath?: (path: string) => void;
  /** 结果区场景：右键菜单带「添加到对话」；独立预览窗口没有输入框，不传。 */
  chat?: boolean;
}) {
  const kind = kindOf(path);
  const [text, setText] = useState<string | null>(null);
  const [url, setUrl] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [enlarged, setEnlarged] = useState(false);
  const blobRef = useRef<string | null>(null);
  // 「⋯」菜单 / 右键 + 预览视图状态（缩放、查找）
  const { actionsMenu, openFileActions } = useFileActionsMenu();
  const zoom = usePreviewView((s) => s.zoom);
  const findOpen = usePreviewView((s) => s.findOpen);
  const setMeta = usePreviewView((s) => s.setMeta);
  const mdRef = useRef<HTMLDivElement | null>(null);

  // 预览视图是全局单份：换文件即重置（缩放回 100%、查找条关闭），旧文件的状态不跟过来。
  useEffect(() => {
    setMeta(kind, null);
    return () => setMeta(null, null);
  }, [kind, setMeta]);
  // 原文到位后再补登记（「复制 Markdown」直接取这份）。
  useEffect(() => {
    if (kind === 'markdown') setMeta(kind, text);
  }, [kind, text, setMeta]);

  // 菜单打开查找条时把焦点交给输入框（MarkdownFind 内部 autoFocus 只在挂载时生效）。
  useEffect(() => {
    if (!findOpen || kind !== 'markdown') return;
    const el = mdRef.current?.parentElement?.querySelector<HTMLInputElement>('.fp-find input');
    el?.focus();
  }, [findOpen, kind]);

  useEffect(() => {
    let alive = true;
    setText(null);
    setUrl(null);
    setErr(null);
    if (blobRef.current) {
      URL.revokeObjectURL(blobRef.current);
      blobRef.current = null;
    }

    if (kind === 'video' || kind === 'audio') {
      // 大体积媒体不做内嵌播放（几百 MB 的成片既占内存又占带宽，播放器跳转也不方便）：
      // 只留一个「打开所在文件夹」的入口，播放交给系统播放器。
      setUrl(null);
    } else if (kind === 'html') {
      // ⚠️ 这里**必须**是 asset 地址而不是 blob：blob URL 没有目录上下文，报告里引用的
      // 相对资源（`./assets/x.png`、`./style.css`）一律解析失败，页面看起来就是一片白。
      // asset 地址形如 `http://asset.localhost/<盘>/<路径>`，相对引用能正常落到同目录。
      setUrl(convertFileSrc(path));
    } else if (kind === 'pdf' || kind === 'image') {
      invoke<number[]>('read_preview_bytes', { path })
        .then((bytes) => {
          if (!alive) return;
          const mime = MIME_BY_EXT[extOf(path)] ?? 'application/octet-stream';
          const blob = new Blob([new Uint8Array(bytes)], { type: mime });
          blobRef.current = URL.createObjectURL(blob);
          setUrl(blobRef.current);
        })
        .catch((e) => alive && setErr(String(e)));
    } else {
      invoke<string | null>('read_preview_text', { path })
        .then((r) => {
          if (!alive) return;

          if (r === null) {
            setErr(t('该文件不是文本，暂不支持预览'));
            return;
          }
          setText(r);
        })
        .catch((e) => alive && setErr(String(e)));
    }
    return () => {
      alive = false;
    };
  }, [path, kind]);

  useEffect(
    () => () => {
      if (blobRef.current) URL.revokeObjectURL(blobRef.current);
    },
    [],
  );

  const name = path.split(/[\\/]/).pop() ?? path;

  return (
    <div
      className="fp-root"
      onContextMenu={(e) => {
        // 右键直接给 WorkBuddy 对齐的文件操作菜单（独立窗口同样可用）。
        e.preventDefault();
        openFileActions(e, path, chat ? { chat: true } : undefined);
      }}
    >

      <div className="fp-body">
        {err ? (
          <p className="fp-msg">{err}</p>
        ) : kind === 'video' || kind === 'audio' ? (
          <div className="fp-media-hint">
            <p className="fp-msg">{t('大体积媒体不做内嵌播放，点下面按钮定位到文件。')}</p>
            <button type="button" className="fp-img-btn" onClick={() => revealInFolder(path)}>
              {t('打开所在文件夹')}
            </button>
          </div>
        ) : kind === 'html' || kind === 'pdf' || kind === 'image' ? (
          url ? (
            kind === 'image' ? (

              <>
                <button type="button" className="fp-img-btn" onClick={() => setEnlarged(true)}>
                  <img className="fp-img" src={url} alt={name} />
                </button>
                {enlarged && (
                  <div
                    className="fp-zoom"
                    role="dialog"
                    aria-modal="true"
                    aria-label={name}
                    onClick={() => setEnlarged(false)}
                  >
                    <img className="fp-zoom-img" src={url} alt={name} />
                  </div>
                )}
              </>
            ) : (
              <iframe
                className="fp-frame"
                src={url}
                title={name}
                // 本地生成的报告要能跑脚本、能按同目录取资源：原来的 `sandbox=""` 把两者都关了。
                // 内容来自本机，asset 协议也只落在本地盘，信任边界与「用浏览器打开这个文件」一致。
                sandbox={
                  kind === 'html'
                    ? 'allow-scripts allow-same-origin allow-forms allow-popups allow-modals'
                    : undefined
                }
              />
            )
          ) : (
            <p className="fp-msg">{t('加载中…')}</p>
          )
        ) : text === null ? (
          <p className="fp-msg">{t('加载中…')}</p>
        ) : kind === 'markdown' ? (
          <>
            {findOpen && <MarkdownFind rootRef={mdRef} />}
            {/* CSS zoom 是标准属性（Chromium/WebView2 稳定支持）：整容器等比缩放，
                markdown 字号与图片一起变，不用逐级换算 rem/em。 */}
            <div
              ref={mdRef}
              className="prose fp-md"
              style={{ zoom: zoom / 100 }}
              onClick={(e) => handleProseClick(e, { onOpenPath })}
              dangerouslySetInnerHTML={{ __html: renderMarkdown(text) }}
            />
          </>
        ) : (

          <MonacoView path={path} source={text} />
        )}
      </div>
      {actionsMenu}
    </div>
  );
}

/* ---------- 查找页面内容（WorkBuddy 对齐）：仅 Markdown 预览 ---------- */

type HighlightCtor = new (...ranges: Range[]) => unknown;
type CSSWithHighlights = { highlights?: Map<string, unknown> };

/** 收集元素下所有含非空文本的节点。 */
function textNodesUnder(root: Element): Text[] {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const out: Text[] = [];
  let n = walker.nextNode();
  while (n) {
    const node = n as Text;
    if (node.nodeValue && node.nodeValue.trim()) out.push(node);
    n = walker.nextNode();
  }
  return out;
}

function MarkdownFind({ rootRef }: { rootRef: RefObject<HTMLDivElement | null> }) {
  const t = useT();
  const [query, setQuery] = useState('');
  const [total, setTotal] = useState(0);
  const [idx, setIdx] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const rangesRef = useRef<Range[]>([]);
  const timerRef = useRef(0);

  const clearHighlights = useCallback(() => {
    const css = CSS as unknown as CSSWithHighlights;
    css.highlights?.delete('fp-find-hit');
    css.highlights?.delete('fp-find-cur');
    rangesRef.current = [];
    setTotal(0);
    setIdx(0);
  }, []);

  // 卸载时清掉高亮，别把上一份文件的痕迹留给下一个预览。
  useEffect(() => clearHighlights, [clearHighlights]);

  const showAt = useCallback((i: number) => {
    const ranges = rangesRef.current;
    if (ranges.length === 0) return;
    const cur = ((i % ranges.length) + ranges.length) % ranges.length;
    setIdx(cur);
    const css = CSS as unknown as CSSWithHighlights;
    const H = (window as unknown as { Highlight?: HighlightCtor }).Highlight;
    if (!css.highlights || !H) return;
    css.highlights.set('fp-find-hit', new H(...ranges));
    css.highlights.set('fp-find-cur', new H(ranges[cur]));
    const el = ranges[cur].startContainer.parentElement;
    el?.scrollIntoView({ block: 'center' });
  }, []);

  // 防抖重建匹配：渲染好的 markdown DOM 稳定（React 不会因无关重渲染重铺 innerHTML），
  // 直接在 DOM 文本节点上建 Range，配 CSS Custom Highlight API 做无侵入高亮。
  useEffect(() => {
    window.clearTimeout(timerRef.current);
    timerRef.current = window.setTimeout(() => {
      const root = rootRef.current;
      const q = query.trim();
      clearHighlights();
      if (!root || !q) return;
      const lower = q.toLowerCase();
      const ranges: Range[] = [];
      for (const node of textNodesUnder(root)) {
        const text = node.nodeValue ?? '';
        const hay = text.toLowerCase();
        let from = hay.indexOf(lower);
        while (from >= 0) {
          const r = document.createRange();
          r.setStart(node, from);
          r.setEnd(node, from + q.length);
          ranges.push(r);
          from = hay.indexOf(lower, from + q.length);
        }
      }
      if (ranges.length === 0) return;
      rangesRef.current = ranges;
      setTotal(ranges.length);
      showAt(0);
    }, 140);
    return () => window.clearTimeout(timerRef.current);
  }, [query, rootRef, clearHighlights, showAt]);

  const step = (d: number) => showAt(idx + d);

  return (
    <div
      className="fp-find"
      onKeyDown={(e) => {
        if (e.key === 'Escape') {
          e.stopPropagation();
          usePreviewView.getState().setFindOpen(false);
        }
      }}
    >
      <input
        ref={inputRef}
        type="text"
        value={query}
        placeholder={t('查找…')}
        onChange={(e) => setQuery(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault();
            step(e.shiftKey ? -1 : 1);
          }
        }}
      />
      <span className="fp-find-count">
        {query.trim() ? (total > 0 ? t('{i} / {n}', { i: idx + 1, n: total }) : t('无匹配')) : ''}
      </span>
      <button type="button" className="fp-find-btn" onClick={() => step(-1)} title={t('上一个')} aria-label={t('上一个')}>
        <Icon name="chevron" size={13} className="fp-find-up" />
      </button>
      <button type="button" className="fp-find-btn" onClick={() => step(1)} title={t('下一个')} aria-label={t('下一个')}>
        <Icon name="chevron" size={13} className="fp-find-down" />
      </button>
      <button
        type="button"
        className="fp-find-btn"
        onClick={() => usePreviewView.getState().setFindOpen(false)}
        title={t('关闭查找')}
        aria-label={t('关闭查找')}
      >
        <Icon name="x" size={13} />
      </button>
    </div>
  );
}
