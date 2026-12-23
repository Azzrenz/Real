import type { CSSProperties, ReactNode } from 'react';

export type IconName =
  | 'water'
  | 'plus'
  | 'x'
  | 'send'
  | 'stop'
  | 'trash'
  | 'chevron'
  | 'chevron-down'
  | 'check'
  | 'sun'
  | 'moon'
  | 'globe'
  | 'list'
  | 'sliders'
  | 'wrench'
  | 'target'
  | 'spark'
  | 'refresh'
  | 'spinner'
  | 'message'
  | 'copy'
  | 'compose'
  | 'pencil'
  | 'search'
  | 'doc'
  | 'folder'
  | 'play'
  | 'sidebar'
  | 'minimize'
  | 'maximize'
  | 'home'
  | 'back'
  | 'undo'
  | 'enter'
  | 'swap'
  | 'wallet'
  | 'external'
  | 'mic'
  | 'thumb-down'
  | 'thumb-up'
  | 'alert'
  | 'history'
  | 'code'
  | 'image'
  | 'sheet'
  | 'data'
  | 'more'
  | 'window'
  | 'save'

const PATHS: Record<IconName, ReactNode> = {
  /* 文件类型用的四个 glyph：代码 / 图片 / 表格 / 数据。
     线宽与其它图标一致（1.8，24 网格），所以和全站图标看起来是一套。 */
  code: (
    <>
      <polyline points="8 7 4 12 8 17" />
      <polyline points="16 7 20 12 16 17" />
      <line x1="13.5" y1="5" x2="10.5" y2="19" />
    </>
  ),
  image: (
    <>
      <rect x="3" y="4" width="18" height="16" rx="2.5" />
      <circle cx="8.5" cy="9.5" r="1.4" />
      <path d="M4 17.5l4.6-4.6a2 2 0 0 1 2.8 0L16 17.5" />
    </>
  ),
  sheet: (
    <>
      <rect x="3" y="4" width="18" height="16" rx="2.5" />
      <line x1="3" y1="9.5" x2="21" y2="9.5" />
      <line x1="9.5" y1="9.5" x2="9.5" y2="20" />
    </>
  ),
  data: (
    <>
      <path d="M9 4.5c-2.2 0-3.4 1.1-3.4 3.2v1.6c0 1.6-1 2.4-2.1 2.7 1.1.3 2.1 1.1 2.1 2.7v1.6c0 2.1 1.2 3.2 3.4 3.2" />
      <path d="M15 4.5c2.2 0 3.4 1.1 3.4 3.2v1.6c0 1.6 1 2.4 2.1 2.7-1.1.3-2.1 1.1-2.1 2.7v1.6c0 2.1-1.2 3.2-3.4 3.2" />
    </>
  ),
  history: (
    <>
      <path d="M3 3v5h5" />
      <path d="M3.05 13A9 9 0 1 0 6 5.3L3 8" />
      <path d="M12 7v5l4 2" />
    </>
  ),
  /* 水滴（品牌标）：与全站图标同 24 网格 1.8 线宽，金色由 .water-* 样式给。 */
  water: (
    <path d="M12 22a7 7 0 0 0 7-7c0-2-1-3.9-3-5.5s-3.5-4-4-6.5c-.5 2.5-2 4.9-4 6.5C6 11.1 5 13 5 15a7 7 0 0 0 7 7z" />
  ),
  plus: (
    <>
      <line x1="12" y1="5" x2="12" y2="19" />
      <line x1="5" y1="12" x2="19" y2="12" />
    </>
  ),
  x: (
    <>
      <line x1="6" y1="6" x2="18" y2="18" />
      <line x1="18" y1="6" x2="6" y2="18" />
    </>
  ),
  send: (
    <>
      <path d="M22 2 11 13" />
      <path d="M22 2 15 22l-4-9-9-4 20-7z" />
    </>
  ),
  stop: <rect x="6.5" y="6.5" width="11" height="11" rx="1.5" />,
  trash: (
    <>
      <path d="M3 6h18" />
      <path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" />
      <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6" />
    </>
  ),
  chevron: <polyline points="9 6 15 12 9 18" />,
  'chevron-down': <polyline points="6 9 12 15 18 9" />,
  check: <polyline points="4 12 10 18 20 6" />,
  sun: (
    <>
      <circle cx="12" cy="12" r="4" />
      <path d="M12 2v2M12 20v2M2 12h2M20 12h2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" />
    </>
  ),
  moon: <path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z" />,
  sliders: (
    <>
      <line x1="4" y1="7" x2="20" y2="7" />
      <circle cx="9" cy="7" r="2.2" />
      <line x1="4" y1="17" x2="20" y2="17" />
      <circle cx="15" cy="17" r="2.2" />
    </>
  ),
  wrench: <path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z" />,
  target: (
    <>
      <circle cx="12" cy="12" r="9" />
      <circle cx="12" cy="12" r="5" />
      <circle cx="12" cy="12" r="1.4" fill="currentColor" stroke="none" />
    </>
  ),
  spark: <path d="M12 3l2.4 6.6L21 12l-6.6 2.4L12 21l-2.4-6.6L3 12l6.6-2.4L12 3z" />,
  refresh: (
    <>
      <path d="M21 12a9 9 0 1 1-2.64-6.36" />
      <polyline points="21 3 21 9 15 9" />
    </>
  ),
  spinner: <path d="M21 12a9 9 0 1 1-9-9" />,
  alert: (
    <>
      <path d="M10.29 3.86 1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z" />
      <line x1="12" y1="9" x2="12" y2="13" />
      <line x1="12" y1="17" x2="12.01" y2="17" />
    </>
  ),
  message: <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />,
  copy: (
    <>
      <rect x="8" y="8" width="12" height="12" rx="2" />
      <path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2" />
    </>
  ),
  compose: (
    <>
      <rect x="3" y="5" width="18" height="14" rx="2" />
      <path d="m15 9 3 3-8 8H7v-3z" />
    </>
  ),
  pencil: <path d="M17 3a2.8 2.8 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5z" />,
  search: (
    <>
      <circle cx="11" cy="11" r="7" />
      <line x1="16.5" y1="16.5" x2="21" y2="21" />
    </>
  ),
  doc: (
    <>
      <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
      <polyline points="14 2 14 8 20 8" />
      <line x1="8" y1="13" x2="16" y2="13" />
      <line x1="8" y1="17" x2="13" y2="17" />
    </>
  ),
  folder: (
    <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
  ),
  play: (
    <polygon points="6 4 20 12 6 20 6 4" />
  ),
  sidebar: (
    <>
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <line x1="9" y1="4" x2="9" y2="20" />
    </>
  ),
  minimize: <line x1="5" y1="12" x2="19" y2="12" />,
  maximize: (
    <>
      <rect x="4.5" y="4.5" width="15" height="15" rx="1.5" />
      <line x1="4.5" y1="9" x2="19.5" y2="9" />
    </>
  ),
  home: (
    <path d="M3 12 12 3l9 9v6a3 3 0 0 1-3 3h-3v-7h-6v7H6a3 3 0 0 1-3-3z" />
  ),
  enter: (
    <>
      <path d="M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4" />
      <polyline points="10 17 15 12 10 7" />
      <line x1="15" y1="12" x2="3" y2="12" />
    </>
  ),
  undo: (
    <>
      <polyline points="1 4 1 10 7 10" />
      <path d="M3.51 15a9 9 0 1 0 2.13-9.36L1 10" />
    </>
  ),
  back: (
    <>
      <polyline points="9 14 4 9 9 4" />
      <path d="M20 20v-7a4 4 0 0 0-4-4H4" />
    </>
  ),
  swap: (
    <>
      <polyline points="8 3 4 7 8 11" />
      <line x1="4" y1="7" x2="15" y2="7" />
      <polyline points="16 21 20 17 16 13" />
      <line x1="20" y1="17" x2="9" y2="17" />
    </>
  ),
  wallet: (
    <>
      <path d="M19 7V5a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-2" />
      <path d="M2 9h18a2 2 0 0 1 2 2v4a2 2 0 0 1-2 2H2" />
      <circle cx="16" cy="13" r="1.4" fill="currentColor" stroke="none" />
    </>
  ),
  external: (
    <>
      <path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" />
      <polyline points="15 3 21 3 21 9" />
      <line x1="10" y1="14" x2="21" y2="3" />
    </>
  ),
  mic: (
    <>
      <rect x="9" y="3" width="6" height="11" rx="3" />
      <path d="M5 11a7 7 0 0 0 14 0" />
      <line x1="12" y1="18" x2="12" y2="21" />
      <line x1="8.5" y1="21" x2="15.5" y2="21" />
    </>
  ),
  list: (
    <>
      <line x1="9" y1="6" x2="20.5" y2="6" />
      <line x1="9" y1="12" x2="20.5" y2="12" />
      <line x1="9" y1="18" x2="20.5" y2="18" />
      <circle cx="4" cy="6" r="1.2" />
      <circle cx="4" cy="12" r="1.2" />
      <circle cx="4" cy="18" r="1.2" />
    </>
  ),
  globe: (
    <>
      <circle cx="12" cy="12" r="9" />
      <line x1="3" y1="12" x2="21" y2="12" />
      <path d="M12 3a13.8 13.8 0 0 1 3.6 9 13.8 13.8 0 0 1-3.6 9 13.8 13.8 0 0 1-3.6-9 13.8 13.8 0 0 1 3.6-9z" />
    </>
  ),
  'thumb-down': (
    <path d="M10 15v4a3 3 0 0 0 3 3l4-9V2H5.72a2 2 0 0 0-2 1.7l-1.38 9a2 2 0 0 0 2 2.3zm7-13h2.67A2.31 2.31 0 0 1 22 4v7a2.31 2.31 0 0 1-2.33 2H17" />
  ),
  'thumb-up': (
    <path d="M14 9V5a3 3 0 0 0-3-3l-4 9v11h11.28a2 2 0 0 0 2-1.7l1.38-9a2 2 0 0 0-2-2.3zM7 22H4.33A2.31 2.31 0 0 1 2 19.7v-7a2.31 2.31 0 0 1 2.33-2H7" />
  ),
  /* 「更多操作」（⋯）与菜单里的窗口/另存为：同 24 网格 1.8 线宽，保持一套视觉。 */
  more: (
    <>
      <circle cx="5" cy="12" r="0.9" />
      <circle cx="12" cy="12" r="0.9" />
      <circle cx="19" cy="12" r="0.9" />
    </>
  ),
  window: (
    <>
      <rect x="3.5" y="4.5" width="17" height="15" rx="2" />
      <line x1="3.5" y1="9" x2="20.5" y2="9" />
    </>
  ),
  save: (
    <>
      <line x1="12" y1="3.5" x2="12" y2="14.5" />
      <polyline points="7.5 10.5 12 15 16.5 10.5" />
      <polyline points="4 15.5 4 19.5 20 19.5 20 15.5" />
    </>
  ),
};

interface IconProps {
  name: IconName;
  size?: number;
  strokeWidth?: number;
  color?: string;
  className?: string;
  style?: CSSProperties;
}

export function Icon({ name, size = 16, strokeWidth = 1.8, color = 'currentColor', className, style }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke={color}
      strokeWidth={strokeWidth}
      strokeLinecap="round"
      strokeLinejoin="round"
      className={className}
      style={style}
      aria-hidden="true"
      focusable="false"
    >
      {PATHS[name]}
    </svg>
  );
}
