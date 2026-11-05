import { useMemo } from 'react';
import { convertFileSrc } from '@tauri-apps/api/core';
import { useT } from '../../../shared/i18n';
import { collectChangedFiles, type ChangedFile } from '../../../app/dock/changedFiles';
import { useDockPanel } from '../../../app/dock/dockPanelStore';
import { openInDock } from '../../../shared/lib/openInDock';
import { FileIcon, extOfPath, fileKindGroup } from '../../../shared/ui/FileIcon';

/**
 * 回复末尾的产物块：**这一轮真正落到盘上的东西**。
 *
 * 为什么放在消息里而不是只靠侧栏：产物是这条回答的一部分——"我改了什么"与
 * "这些文件在哪"分开两个地方看，等于让用户自己对时间线。侧栏留给"整个任务的清单"。
 *
 * 归属怎么定：直接用**本轮的 nodes** 跑 `collectChangedFiles`。
 * 不按时间窗猜——时间窗会被"跨轮重复写同一个文件"搞错，而 nodes 本来就是逐轮的。
 * （`useDockSync` 是给分离窗口听 Tauri 事件的，主窗口拿不到，别用在这里。）
 */

const IMG_EXT = new Set(['png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'svg', 'ico', 'avif']);
/** 一行 4 个、两行到头；再多的折进"查看全部"。 */
const SHOWN = 8;

const KIND_LABEL: Record<string, string> = {
  code: '源码',
  image: '图片',
  sheet: '表格',
  data: '数据',
  doc: '文档',
  web: '网页',
};

function isImage(p: string): boolean {
  return IMG_EXT.has(extOfPath(p));
}

/** 浏览器预览里没有 asset 协议，取不到就退回类型图标。 */
function assetOf(path: string): string | null {
  try {
    return convertFileSrc(path);
  } catch {
    return null;
  }
}

export function InlineArtifacts({ nodes }: { nodes: readonly unknown[] }) {
  const t = useT();
  const openArtifacts = useDockPanel((s) => s.openArtifacts);

  const files = useMemo(
    () =>
      // 产物面板回答的是"这轮产出了什么能看的东西"，不是"改了哪些文件"。
      // 源码改动去文件树 / 侧栏看；这里留图片、文档、表格、数据、网页这几类。
      collectChangedFiles(nodes as Parameters<typeof collectChangedFiles>[0]).filter(
        (f) => fileKindGroup(f.path) !== 'code',
      ),
    [nodes],
  );

  if (files.length === 0) return null;

  const shown = files.slice(0, SHOWN);
  const hidden = files.length - shown.length;

  return (
    <div className="inline-art" data-testid="inline-artifacts">
      <div className="ia-grid">
        {shown.map((f: ChangedFile) => {
          const url = isImage(f.path) ? assetOf(f.path) : null;
          const ext = extOfPath(f.path);
          // 点击与正文里的路径走同一条通道：侧栏是独立窗口，只改 store 不会在那儿显示。
          return (
            <button
              type="button"
              key={f.path}
              className="ia-card"
              title={f.path}
              onClick={() => void openInDock(f.path)}
            >
              {url ? (
                <img className="ia-media ia-media--shot" src={url} alt={f.name} loading="lazy" />
              ) : (
                <span className="ia-media ia-media--icon">
                  <FileIcon path={f.path} size={40} />
                </span>
              )}
              <span className="ia-body">
                <span className="ia-name">{f.name}</span>
                <span className="ia-meta">
                  {t(KIND_LABEL[fileKindGroup(f.path)])}
                  {ext ? ` · ${ext.toUpperCase()}` : ''}
                </span>
              </span>
            </button>
          );
        })}
      </div>

      <button type="button" className="ia-more" onClick={openArtifacts}>
        {hidden > 0
          ? t('查看全部 {n} 个产物（还有 {m} 个）', { n: files.length, m: hidden })
          : t('查看全部 {n} 个产物', { n: files.length })}
        <span className="ia-more-arrow" aria-hidden>
          →
        </span>
      </button>
    </div>
  );
}
