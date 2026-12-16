import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { useT } from '../../shared/i18n';
import { toolActionZh } from '../../features/tools/lib/labels';
import { http } from '../../services/http';
import { Icon } from '../../shared/ui/icons';
import type { ChangedFile } from './changedFiles';
import type { ResultSummary } from './resultTypes';
import { ResultSummaryBar } from './ResultSummaryBar';
import { useFileMenu } from '../../shared/ui/FileContextMenu';

interface RecentFile {
  name: string;
  path: string;
  size: number;
  modified: number;
}

function extOf(p: string): string {
  const i = p.lastIndexOf('.');
  return i < 0 ? '' : p.slice(i + 1).toLowerCase();
}

function ago(sec: number, t: ReturnType<typeof useT>): string {
  if (!sec) return '—';
  const d = Math.max(0, Date.now() / 1000 - sec);
  if (d < 60) return t('刚刚');
  if (d < 3600) return t('{n} 分钟前', { n: Math.floor(d / 60) });
  if (d < 86400) return t('{n} 小时前', { n: Math.floor(d / 3600) });
  return t('{n} 天前', { n: Math.floor(d / 86400) });
}

/** 变更页：本轮真正写盘的文件（含源码），外加工作区里的记忆/工作日志入口。 */
export function ChangesPanel({
  files,
  summary,
  onOpen,
}: {
  files: ChangedFile[];
  summary: ResultSummary;
  onOpen: (path: string) => void;
}) {
  const t = useT();
  const [logs, setLogs] = useState<RecentFile[] | null>(null);
  const { fileMenu, openFileMenu } = useFileMenu();

  useEffect(() => {
    let alive = true;
    invoke<string>('workspace_root')
      .then((root) => http.get<RecentFile[]>(`/api/memory/files?workspace=${encodeURIComponent(root)}`))
      .then((r) => { if (alive) setLogs(r); })
      .catch(() => { if (alive) setLogs([]); });
    return () => { alive = false; };
  }, []);

  return (
    <div className="panel-pad">
      <ResultSummaryBar summary={summary} />

      <div className="panel-head">
        <Icon name="list" size={13} />
        <span className="panel-head-title">{t('本轮改动')}</span>
      </div>
      {files.length === 0 ? (
        <p className="dock-msg">{t('本轮还没有写盘文件')}</p>
      ) : (
        <ul className="art-list">
          {files.map((f) => (
            <li key={f.path}>
              <button
                type="button"
                className="art-row"
                onClick={() => onOpen(f.path)}
                onContextMenu={(e) => openFileMenu(e, f.path)}
                title={f.path}
              >
                <span className="file-dot" data-ext={extOf(f.path)} aria-hidden />
                <span className="art-main">
                  <span className="art-name">{f.name}</span>
                  <span className="art-sub">{t(toolActionZh(f.tool))}</span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}

      <div className="panel-sub">{t('记忆与工作日志')}</div>
      {logs === null ? (
        <p className="dock-msg">{t('读取中…')}</p>
      ) : logs.length === 0 ? (
        <p className="dock-msg">{t('还没有日志')}</p>
      ) : (
        <ul className="art-list">
          {logs.map((f) => (
            <li key={f.path}>
              <button
                type="button"
                className="art-row"
                onClick={() => onOpen(f.path)}
                onContextMenu={(e) => openFileMenu(e, f.path)}
                title={f.path}
              >
                <span className="file-dot" data-ext="md" aria-hidden />
                <span className="art-main">
                  <span className="art-name">
                    {f.name === 'MEMORY.md' ? t('长期记忆') : f.name.replace(/\.md$/, '')}
                  </span>
                  <span className="art-sub">{ago(f.modified, t)}</span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
      {fileMenu}
    </div>
  );
}
