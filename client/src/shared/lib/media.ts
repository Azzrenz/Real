import { convertFileSrc } from '@tauri-apps/api/core';

/**
 * 图片路径的判定与显示地址，只此一份。
 *
 * 以前这段散在产物面板、产物条、文件预览三处，各自的扩展名清单还不一样
 * （`svg` / `avif` 有的认有的不认），于是"同一张图在消息里有缩略图、在结果区
 * 只有图标"。图片就是图片，判定应收在一处。
 */

const IMG_EXT = new Set([
  'png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'svg', 'ico', 'avif', 'tif', 'tiff',
]);

/** 去掉查询串/哈希再取扩展名：`a.png?v=2` 仍是图。 */
export function extOf(path: string): string {
  const clean = (path ?? '').split(/[?#]/)[0];
  const i = clean.lastIndexOf('.');
  return i >= 0 ? clean.slice(i + 1).toLowerCase() : '';
}

export function isImagePath(path: string): boolean {
  return IMG_EXT.has(extOf(path));
}

/**
 * 本机路径 → WebView 能加载的地址（asset 协议）。
 * 浏览器预览里没有这个协议，返回 null —— 调用方据此决定"不摆一张裂图"。
 */
export function assetUrl(path: string): string | null {
  const p = (path ?? '').trim();
  if (!p) return null;
  try {
    return convertFileSrc(p);
  } catch {
    return null;
  }
}

/**
 * 正文里写出来的本机图片路径。只认绝对路径（盘符 / UNC / file://）——
 * 相对路径的基准目录在这里无从得知，猜错了会去加载一张不相干的图。
 */
export function isLocalFilePath(src: string): boolean {
  const s = (src ?? '').trim();
  if (!s) return false;
  if (/^file:\/\//i.test(s)) return true;
  if (/^[A-Za-z]:[\\/]/.test(s)) return true;
  return /^\\\\/.test(s);
}

/** `file:///D:/a.png` → `D:/a.png`；其它原样返回。 */
export function localPathOfFileUrl(src: string): string {
  const s = (src ?? '').trim();
  if (!/^file:\/\//i.test(s)) return s;
  try {
    const u = new URL(s);
    let p = decodeURIComponent(u.pathname);
    // /D:/x → D:/x（Windows 的盘符前面那个斜杠要去掉）
    if (/^\/[A-Za-z]:/.test(p)) p = p.slice(1);
    return p;
  } catch {
    return s;
  }
}

/**
 * 工作区根：模型在正文里写的多是**相对路径**（`artifacts/chart.png`），拼它才能落到
 * 真实文件上。根是全 App 一个（与 `openResults` 的解析口径一致），启动时取一次缓存，
 * 这样同步的 markdown 渲染也能用 —— 否则渲染时拿不到，只能显示一张裂图。
 */
let workspaceRoot = '';

export function setWorkspaceRoot(root: string): void {
  workspaceRoot = (root ?? '').trim().replace(/[\\/]+$/, '');
}

export function workspaceRootOf(): string {
  return workspaceRoot;
}

/** 正文里的图片引用 → 本机绝对路径；网页地址、data URL、或根还没拿到时返回 ''。 */
export function absImagePath(src: string): string {
  const s = (src ?? '').trim();
  if (!s) return '';
  if (/^(https?:|data:|blob:|asset:)/i.test(s)) return '';
  if (isLocalFilePath(s)) return localPathOfFileUrl(s);
  if (!workspaceRoot) return '';
  // 以 `/` 开头但又是相对引用的情况（`/artifacts/x.png`）按工作区根拼，不去猜文件系统根。
  return `${workspaceRoot}/${s.replace(/^[\\/]+/, '')}`;
}
