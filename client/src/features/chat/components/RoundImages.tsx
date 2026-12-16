import { collectDeliverables } from '../../../app/dock/changedFiles';
import { assetUrl, isImagePath } from '../../../shared/lib/media';
import type { LightboxItem } from '../../../shared/store/lightboxStore';

/**
 * 一轮里出现过的图片集合（写盘产物 + 各工具步骤看到/产出的图）。
 *
 * 图片不再在回答下方另铺一条缩略图带：图属于它所在的那一步 —— 工具行缩略图 / 展开
 * 详情里的画廊（见 ToolCard）。过程收起时图跟着过程一起折进去，展开那一步才看得到。
 * 这里只保留「按路径重合」给工具行兜底取缩略图用的口径。
 */
export function roundImageItems(nodes: readonly unknown[]): LightboxItem[] {
  const out: LightboxItem[] = [];
  const seen = new Set<string>();
  const add = (path: string, name?: string) => {
    const key = path.trim().toLowerCase();
    if (!key || seen.has(key)) return;
    const url = assetUrl(path);
    // 浏览器预览里没有 asset 协议：宁可整块不显示，也不摆一张裂图。
    if (!url) return;
    seen.add(key);
    const parts = path.split(/[\\/]/).filter(Boolean);
    out.push({ path, url, name: name || parts[parts.length - 1] || path });
  };
  for (const f of collectDeliverables(nodes as Parameters<typeof collectDeliverables>[0])) {
    if (!isImagePath(f.path)) continue;
    add(f.path, f.name);
  }
  for (const n of nodes as Array<{ type?: string; images?: Array<{ path?: unknown; name?: unknown }> }>) {
    if (!n || n.type !== 'tool' || !Array.isArray(n.images)) continue;
    for (const im of n.images) {
      if (typeof im?.path !== 'string') continue;
      add(im.path, typeof im.name === 'string' ? im.name : undefined);
    }
  }
  return out;
}
