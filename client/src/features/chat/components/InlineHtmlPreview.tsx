import { useMemo } from 'react';
import { useT } from '../../../shared/i18n';
import { collectDeliverables } from '../../../app/dock/changedFiles';
import { assetUrl } from '../../../shared/lib/media';
import { openInResults } from '../../../shared/lib/openResults';
import { FileIcon } from '../../../shared/ui/FileIcon';
import { Icon } from '../../../shared/ui/icons';
import { useFileMenu } from '../../../shared/ui/FileContextMenu';

/**
 * 本轮生成的网页（`.html` / `.htm`）——内联缩略预览卡。
 *
 * 为什么不是再给一个文件 chip：网页这种东西"看名字不知道长什么样"，只列文件名
 * 等于让用户逐个点开才知道做对了没有。这里直接缩一份真实的渲染结果，扫一眼就能判断。
 *
 * 缩略图是**只读**的：iframe 上 `pointer-events: none`，点击一律落到外层按钮（进结果区
 * 的完整预览）。不在这里内嵌第二个可滚动的网页——那是结果区 WebBrowser 的活。
 */

const SHOWN = 2;

/** 缩略图的缩放比写在 CSS 里：按 640×400 的视口渲染再缩到卡片大小，比直接给一个
 *  232px 宽的视口更接近真实排版（窄视口会把整站挤成手机版，预览就失真了）。 */

export function InlineHtmlPreview({ nodes, live }: { nodes: readonly unknown[]; live?: boolean }) {
  const t = useT();
  const { fileMenu, openFileMenu } = useFileMenu();
  const files = useMemo(
    () =>
      collectDeliverables(nodes as Parameters<typeof collectDeliverables>[0]).filter((f) =>
        /\.html?$/i.test(f.path),
      ),
    [nodes],
  );

  if (files.length === 0) return null;

  const shown = files.slice(0, SHOWN);
  const hidden = files.length - shown.length;

  return (
    <div className="web-cards" data-live={live ? 'true' : undefined} data-testid="inline-html-preview">
      {shown.map((f) => {
        const url = assetUrl(f.path);
        return (
          <div className="web-card" key={f.path} onContextMenu={(e) => openFileMenu(e, f.path)}>
            {/* iframe 不能嵌在 button 里（button 的内存模型不许交互后代），所以用
                一张透明热区盖在上面：整块可点，缩略图本身不接收指针。 */}
            <div className="web-card-shot">
              {url ? (
                <iframe
                  className="web-card-frame"
                  src={url}
                  title={f.name}
                  loading="lazy"
                  scrolling="no"
                  tabIndex={-1}
                  aria-hidden
                  // 与结果区预览同一套信任口径（内容来自本机盘）。缩略图只读：
                  // pointer-events 关掉，脚本照跑（图表要它），但用户点不到也滚不动。
                  sandbox="allow-scripts allow-same-origin"
                />
              ) : (
                <span className="web-card-fallback">
                  <FileIcon path={f.path} size={18} />
                </span>
              )}
              <button
                type="button"
                className="web-card-hit"
                title={t('在结果区预览：{path}', { path: f.path })}
                aria-label={t('在结果区预览：{path}', { path: f.path })}
                onClick={() => void openInResults(f.path)}
              >
                <span className="web-card-open">
                  <Icon name="external" size={12} />
                  {t('打开预览')}
                </span>
              </button>
            </div>
            <div className="web-card-meta">
              <FileIcon path={f.path} size={12} boxed={false} className="web-card-icon" />
              <span className="web-card-name" title={f.path}>{f.name}</span>
            </div>
          </div>
        );
      })}
      {hidden > 0 && (
        <button
          type="button"
          className="web-card-more"
          onClick={() => void openInResults(shown[0].path)}
        >
          {t('还有 {n} 个网页', { n: hidden })}
        </button>
      )}
      {fileMenu}
    </div>
  );
}
