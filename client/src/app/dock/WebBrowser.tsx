import { useEffect, useState } from 'react';
import { convertFileSrc } from '@tauri-apps/api/core';
import { Icon } from '../../shared/ui/icons';
import { useT } from '../../shared/i18n';
import { resolveLocalPath } from '../../shared/lib/openResults';
import { openExternal, openPathExternal, revealInFolder } from '../../shared/lib/openExternal';
import { useTextMenu } from '../../shared/ui/TextContextMenu';
import { useDockPanel } from './dockPanelStore';
import type { ChangedFile } from './changedFiles';

function isHttp(u: string): boolean {
  return /^https?:\/\//i.test(u);
}

/** 本地页面走 asset 协议（相对资源能落到同目录），网址直接用原地址。 */
function srcOf(path: string): string {
  return isHttp(path) ? path : convertFileSrc(path);
}

function titleOf(path: string): string {
  const segs = path.split(/[\\/]/).filter(Boolean);
  return segs[segs.length - 1] ?? path;
}

/**
 * 结果区的「网页」页：一个内置浏览器。
 *
 * 多个页签各有自己的地址与前进/后退历史；地址栏既收本地路径（相对工作区根补全），
 * 也收 http(s) 网址。本轮生成的网页在下方列出，一点就开。
 */
export function WebBrowser({ suggestions }: { suggestions: ChangedFile[] }) {
  const t = useT();
  const tabs = useDockPanel((s) => s.webTabs);
  const activeId = useDockPanel((s) => s.webActiveId);
  const openWeb = useDockPanel((s) => s.openWeb);
  const closeWeb = useDockPanel((s) => s.closeWeb);
  const { textMenu, openTextMenu } = useTextMenu();
  const navigateWeb = useDockPanel((s) => s.navigateWeb);
  const webBack = useDockPanel((s) => s.webBack);
  const webForward = useDockPanel((s) => s.webForward);

  const active = tabs.find((w) => w.id === activeId) ?? null;
  const [addr, setAddr] = useState('');
  const [nonce, setNonce] = useState(0);

  useEffect(() => {
    if (!active) return;
    setAddr(active.path === 'about:blank' ? '' : active.path);
  }, [active?.id, active?.path]);

  const go = async () => {
    const raw = addr.trim();
    if (!raw) return;
    const target = isHttp(raw) ? raw : await resolveLocalPath(raw);
    if (!active) {
      openWeb(target);
      return;
    }
    navigateWeb(active.id, target);
  };

  return (
    <div className="wb-root">
      <div className="wb-tabs" role="tablist" aria-label={t('网页页签')}>
        {tabs.map((w) => (
          <span key={w.id} className={`wb-tab${w.id === activeId ? ' on' : ''}`}>
            <button
              type="button"
              className="wb-tab-name"
              onClick={() => openWeb(w.path)}
              onContextMenu={(e) => openTextMenu(e, [
                { label: '复制地址', icon: 'copy', run: () => void navigator.clipboard.writeText(w.path) },
                {
                  label: '在外部打开', icon: 'external',
                  run: () => void (isHttp(w.path) ? openExternal(w.path) : openPathExternal(w.path)),
                },
                ...(!isHttp(w.path) ? [{
                  label: '打开所在文件夹', icon: 'folder',
                  run: () => void revealInFolder(w.path),
                }] : []),
                { label: '关闭这个页签', icon: 'x', separatorBefore: true, run: () => closeWeb(w.id) },
              ])}
              title={w.path}
            >
              {titleOf(w.path)}
            </button>
            <button
              type="button"
              className="wb-tab-x"
              onClick={() => closeWeb(w.id)}
              title={t('关闭')}
              aria-label={t('关闭')}
            >
              <Icon name="x" size={11} />
            </button>
          </span>
        ))}
        <button
          type="button"
          className="wb-new"
          onClick={() => {
            openWeb('about:blank');
            setAddr('');
          }}
          title={t('新标签页')}
          aria-label={t('新标签页')}
        >
          <Icon name="plus" size={13} />
        </button>
      </div>

      <div className="wb-bar">
        <button
          type="button"
          className="wb-act"
          disabled={!active || active.cursor <= 0}
          onClick={() => active && webBack(active.id)}
          title={t('后退')}
          aria-label={t('后退')}
        >
          <Icon name="back" size={13} />
        </button>
        <button
          type="button"
          className="wb-act"
          disabled={!active || active.cursor >= active.history.length - 1}
          onClick={() => active && webForward(active.id)}
          title={t('前进')}
          aria-label={t('前进')}
        >
          <Icon name="back" size={13} className="wb-flip" />
        </button>
        <button
          type="button"
          className="wb-act"
          disabled={!active}
          onClick={() => setNonce((n) => n + 1)}
          title={t('刷新')}
          aria-label={t('刷新')}
        >
          <Icon name="refresh" size={13} />
        </button>
        <input
          className="wb-addr"
          value={addr}
          placeholder={t('本地路径或网址')}
          spellCheck={false}
          onChange={(e) => setAddr(e.target.value)}
          onContextMenu={(e) => openTextMenu(e, [
            { label: '复制地址', icon: 'copy', run: () => void navigator.clipboard.writeText(addr) },
            {
              label: '在外部浏览器打开', icon: 'external',
              run: () => {
                if (isHttp(addr)) void openExternal(addr);
                else if (addr.trim()) void openPathExternal(addr.trim());
              },
            },
            ...(!isHttp(addr) && addr.trim() ? [{
              label: '打开所在文件夹', icon: 'folder',
              run: () => void revealInFolder(addr.trim()),
            }] : []),
          ])}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing || e.keyCode === 229) return;
            if (e.key === 'Enter') void go();
          }}
        />
        <button type="button" className="wb-go" onClick={() => void go()} title={t('打开')} aria-label={t('打开')}>
          {t('打开')}
        </button>
      </div>

      {active && active.path !== 'about:blank' ? (
        <iframe
          className="wb-frame"
          key={`${active.id}:${active.cursor}:${nonce}`}
          src={srcOf(active.path)}
          title={titleOf(active.path)}
          sandbox="allow-scripts allow-same-origin allow-forms allow-popups allow-modals"
        />
      ) : (
        <div className="wb-empty">
          <p className="dock-msg">{t('在上面输入地址，或从下面的本轮网页里挑一个。')}</p>
        </div>
      )}

      {suggestions.length > 0 && (
        <div className="wb-suggest">
          <div className="panel-sub">{t('本轮网页')}</div>
          <ul className="art-list">
            {suggestions.map((f) => (
              <li key={f.path}>
                <button type="button" className="art-row" onClick={() => openWeb(f.path)} title={f.path}>
                  <span className="file-dot" data-ext="html" aria-hidden />
                  <span className="art-main">
                    <span className="art-name">{f.name}</span>
                    <span className="art-sub">{f.path}</span>
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}
      {textMenu}
    </div>
  );
}
