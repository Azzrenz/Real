import { Icon } from './icons';
import type { IconName } from './icons';

/**
 * 文件类型图标：**全站唯一一处"什么扩展名长什么样"**。
 *
 * 颜色不在这里定，走 `styles/file-kind.css` 的 `--tone`——同一个 `data-ext` 同时给
 * 小圆点（列表用）和这个图标（卡片用）上色，两处永远不会跑偏。
 */

export type FileGroup =  'code' | 'image' | 'sheet' | 'data' | 'doc' | 'web';

const GROUP_BY_EXT: Record<string, FileGroup> = {
  ts: 'code', tsx: 'code', js: 'code', jsx: 'code', mjs: 'code', cjs: 'code',
  vue: 'code', svelte: 'code', py: 'code', go: 'code', java: 'code', rs: 'code',
  c: 'code', h: 'code', cpp: 'code', hpp: 'code', cs: 'code', rb: 'code',
  php: 'code', swift: 'code', kt: 'code', sql: 'code', sh: 'code', bash: 'code',
  bat: 'code', ps1: 'code', css: 'code', scss: 'code', less: 'code',

  html: 'web', htm: 'web', xml: 'web',

  png: 'image', jpg: 'image', jpeg: 'image', gif: 'image', webp: 'image',
  svg: 'image', bmp: 'image', ico: 'image', avif: 'image',

  csv: 'sheet', tsv: 'sheet', xls: 'sheet', xlsx: 'sheet', ods: 'sheet',

  json: 'data', jsonl: 'data', yaml: 'data', yml: 'data', toml: 'data',
  ini: 'data', env: 'data', lock: 'data',

  md: 'doc', markdown: 'doc', txt: 'doc', doc: 'doc', docx: 'doc', pdf: 'doc',
  rtf: 'doc', odt: 'doc', ppt: 'doc', pptx: 'doc', odp: 'doc',
};

const ICON_BY_GROUP: Record<FileGroup, IconName> = {
  code: 'code',
  image: 'image',
  sheet: 'sheet',
  data: 'data',
  doc: 'doc',
  web: 'globe',
};

export function extOfPath(p: string): string {
  const base = p.split(/[\\/]/).pop() ?? p;
  const i = base.lastIndexOf('.');
  return i <= 0 ? '' : base.slice(i + 1).toLowerCase();
}

export function fileKindGroup(path: string): FileGroup {
  return GROUP_BY_EXT[extOfPath(path)] ?? 'doc';
}

export function fileIconName(path: string): IconName {
  return ICON_BY_GROUP[fileKindGroup(path)];
}

/**
 * @param path  用来判类型
 * @param size  字形尺寸；底座按 1.7 倍走（视觉上与外框同宽）
 * @param boxed 是否画底座。列表里的 5px 圆点用不到它，卡片要大底座。
 */
export function FileIcon({
  path,
  size = 18,
  boxed = true,
  className,
}: {
  path: string;
  size?: number;
  boxed?: boolean;
  className?: string;
}) {
  const ext = extOfPath(path);
  return (
    <span
      className={`file-icon${boxed ? '' : ' file-icon--bare'}${className ? ` ${className}` : ''}`}
      data-ext={ext}
      style={boxed ? { width: Math.round(size * 1.7), height: Math.round(size * 1.7) } : undefined}
      aria-hidden
    >
      <Icon name={fileIconName(path)} size={size} strokeWidth={1.7} />
    </span>
  );
}
