import { useEffect } from 'react';
import { createPortal } from 'react-dom';
import { useT } from '../i18n';
import { Icon } from './icons';
import { useLightbox, type LightboxItem } from '../store/lightboxStore';
import { openInResults } from '../lib/openResults';
import { systemApi } from '../../services/domains/system';
import { useToastStore } from '../store/toastStore';
import { useTextMenu } from './TextContextMenu';
import './image-viewer.css';

function fail(err: unknown) {
  useToastStore.getState().show((err as Error).message || String(err), 'error');
}

/**
 * 全屏大图 + 多图切换。挂在 App 根部一份，任何地方 `useLightbox.getState().open()` 即可。
 *
 * 键盘：← → 切换，Esc 关闭。点击图片外的空白关闭，点图片/标题栏不关闭（避免误触）。
 * 标题栏贴在图片上沿、与图片同宽同框，标题、计数与动作都在那一条里，不再占整页顶部。
 * 有本机路径的图才给"结果区 / 文件夹 / 复制路径"三个动作 —— 用户发来的图只有数据，
 * 给一个点了没反应的按钮不如不给。
 */
export function ImageLightbox() {
  const t = useT();
  const items = useLightbox((s) => s.items);
  const index = useLightbox((s) => s.index);
  const close = useLightbox((s) => s.close);
  const step = useLightbox((s) => s.step);
  const select = useLightbox((s) => s.select);
  const { textMenu, openTextMenu } = useTextMenu();

  const open = items.length > 0;

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        close();
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault();
        step(-1);
      } else if (e.key === 'ArrowRight') {
        e.preventDefault();
        step(1);
      }
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [open, close, step]);

  if (!open) return null;
  const cur: LightboxItem = items[Math.min(index, items.length - 1)];

  const copyPath = () => {
    if (!cur.path) return;
    void navigator.clipboard.writeText(cur.path).then(
      () => useToastStore.getState().show(t('已复制路径'), 'ok'),
      (e) => fail(e),
    );
  };

  return createPortal(
    <div
      className="img-lb"
      role="dialog"
      aria-modal="true"
      aria-label={cur.name}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) close();
      }}
    >
      <div
        className="img-lb-stage"
        onMouseDown={(e) => {
          if (e.target === e.currentTarget) close();
        }}
      >
        {items.length > 1 && (
          <button
            type="button"
            className="img-lb-nav prev"
            onClick={() => step(-1)}
            title={t('上一张')}
            aria-label={t('上一张')}
          >
            <Icon name="chevron" size={18} />
          </button>
        )}
        <div className="img-lb-frame" onMouseDown={(e) => e.stopPropagation()}>
          <div className="img-lb-bar">
            <span className="img-lb-name" title={cur.path || cur.name}>{cur.name}</span>
            {items.length > 1 && (
              <span className="img-lb-count">{index + 1} / {items.length}</span>
            )}
            <span className="img-lb-acts">
              {cur.path && (
                <button type="button" className="img-lb-act" onClick={() => { openInResults(cur.path!); close(); }}>
                  {t('在右侧预览')}
                </button>
              )}
              {cur.path && (
                <button type="button" className="img-lb-act" onClick={() => void systemApi.reveal(cur.path!).catch(fail)}>
                  {t('打开文件夹')}
                </button>
              )}
              {cur.path && (
                <button type="button" className="img-lb-act" onClick={copyPath}>
                  {t('复制路径')}
                </button>
              )}
              <button type="button" className="img-lb-close" onClick={close} title={t('关闭')} aria-label={t('关闭')}>
                <Icon name="x" size={15} />
              </button>
            </span>
          </div>
          <img
            className="img-lb-img"
            src={cur.url}
            alt={cur.name}
            onContextMenu={(e) => openTextMenu(e, [
              { label: '复制文件名', icon: 'copy', run: () => void navigator.clipboard.writeText(cur.name) },
              ...(cur.path ? [
                { label: '复制路径', icon: 'doc', run: copyPath },
                { label: '打开所在文件夹', icon: 'folder', run: () => void systemApi.reveal(cur.path!).catch(fail) },
              ] : []),
              { label: '关闭大图', icon: 'x', separatorBefore: true, run: close },
            ])}
          />
        </div>
        {items.length > 1 && (
          <button
            type="button"
            className="img-lb-nav next"
            onClick={() => step(1)}
            title={t('下一张')}
            aria-label={t('下一张')}
          >
            <Icon name="chevron" size={18} />
          </button>
        )}
      </div>

      {items.length > 1 && (
        <div className="img-lb-thumbs">
          {items.map((it, i) => (
            <button
              key={`${it.path || it.name}-${i}`}
              type="button"
              className={`img-lb-thumb${i === index ? ' on' : ''}`}
              onClick={() => select(i)}
              title={it.name}
              aria-label={it.name}
              aria-current={i === index}
            >
              <img src={it.url} alt="" loading="lazy" />
            </button>
          ))}
        </div>
      )}
      {textMenu}
    </div>,
    document.body,
  );
}
