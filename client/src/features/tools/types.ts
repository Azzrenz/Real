
/** 工具步骤涉及的图片（后端 tool 事件 images：读图 / 截屏 / 切图裁剪产物）。 */
export interface ToolImage {
  path: string;
  mime?: string;
  name?: string;
}

export interface ToolCard {
  type: 'tool';
  stepId?: string;
  name: string;
  path?: string;
  args?: unknown;
  status: 'running' | 'success' | 'warning' | 'error' | 'cancelled';
  durationMs?: number;
  summary?: string;
  reason?: string;
  exitCode?: number;
  startedAt?: string;
  elapsedMs?: number;
  /** 这一步看到/产出的图（本地路径；前端转 assetUrl 出缩略图）。 */
  images?: ToolImage[];
}
