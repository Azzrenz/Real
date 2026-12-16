import { useMemo } from 'react';
import { useT } from '../../../shared/i18n';
import { collectDeliverables, type ChangedFile } from '../../../app/dock/changedFiles';
import { useDockPanel } from '../../../app/dock/dockPanelStore';
import { openInResults } from '../../../shared/lib/openResults';
import { isImagePath } from '../../../shared/lib/media';
import { FileIcon } from '../../../shared/ui/FileIcon';
import { useFileMenu } from '../../../shared/ui/FileContextMenu';

/**
 * 回复末尾的产物块：**这一轮真正交付给用户的东西**。
 *
 * 为什么放在消息里而不是只靠侧栏：产物是这条回答的一部分——"我改了什么"与
 * "这些文件在哪"分开两个地方看，等于让用户自己对时间线。侧栏留给"整个任务的清单"。
 *
 * 归属怎么定：直接用**本轮的 nodes** 跑 `collectChangedFiles`。
 * 不按时间窗猜——时间窗会被"跨轮重复写同一个文件"搞错，而 nodes 本来就是逐轮的。
 * 结果区就在同一个 React 树里，直接读同一份 chatStore，不再需要跨窗同步。
 *
 * 图片不在这里出 chip：它们属于各自所在的那一步（工具行缩略图 / 展开详情画廊，
 * 点开是同一个大图查看器），过程收起就跟着折进去。这条只留"非图片产物"的文件入口。
 */

/** 一行放得下的入口数；再多的折进「还有 N 个」，点开去产物面板看全。 */
const SHOWN = 4;

/** 标头用「一组产物」的四格图标，不用单文件图标——两者语义不同。 */
function StackMark() {
  return (
    <svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4" aria-hidden>
      <rect x="2" y="2" width="5" height="5" rx="1" />
      <rect x="9" y="2" width="5" height="5" rx="1" />
      <rect x="2" y="9" width="5" height="5" rx="1" />
      <rect x="9" y="9" width="5" height="5" rx="1" />
    </svg>
  );
}

export function InlineArtifacts({ nodes, roundId }: { nodes: readonly unknown[]; roundId?: string }) {
  const t = useT();
  const openArtifacts = useDockPanel((s) => s.openArtifacts);
  const { fileMenu, openFileMenu } = useFileMenu();

  const files = useMemo(
    () =>
      // 产物面板回答的是"这轮产出了什么能看的东西"，不是"改了哪些文件"。
      // 源码改动去文件树 / 侧栏看；系统记账（MEMORY.md / worklog / 附件 / 中间脚本）
      // 一律不算产物，否则一张记账卡片会把真正的图挤下去。
      // 图片和网页已各有内联预览（图 / 网页卡），这里只留其余文件入口，免得同一件东西出现两次。
      collectDeliverables(nodes as Parameters<typeof collectDeliverables>[0]).filter(
        (f) => !isImagePath(f.path) && !/\.html?$/i.test(f.path),
      ),
    [nodes],
  );

  if (files.length === 0) return null;

  const shown = files.slice(0, SHOWN);
  const hidden = files.length - shown.length;

  return (
    <div className="inline-art" data-testid="inline-artifacts">
      <div className="ia-bar">
        <div className="ia-head">
          <span className="ia-mark">
            <StackMark />
          </span>
          <span className="ia-title">{t('本轮产物')}</span>
          <span className="ia-count">{files.length}</span>
          <button type="button" className="ia-open" onClick={() => openArtifacts(roundId)}>
            {t('在右侧预览')}
            <span aria-hidden>→</span>
          </button>
        </div>
        <div className="ia-rule" />
        <div className="ia-chips">
          {shown.map((f: ChangedFile) => (
            // 点击与正文里的路径走同一条通道：统一送到主界面的结果区。
            <button
              type="button"
              key={f.path}
              className="ia-chip"
              title={f.path}
              onClick={() => void openInResults(f.path)}
              onContextMenu={(e) => openFileMenu(e, f.path)}
            >
              <FileIcon path={f.path} size={12} boxed={false} className="ia-chip-icon" />
              <span className="ia-chip-name">{f.name}</span>
            </button>
          ))}
          {hidden > 0 && (
            <button type="button" className="ia-chip ia-chip--more" onClick={() => openArtifacts(roundId)}>
              {t('还有 {n} 个', { n: hidden })}
            </button>
          )}
        </div>
      </div>
      {fileMenu}
    </div>
  );
}
