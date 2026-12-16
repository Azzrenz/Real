/** "Did this call touch the disk?" -- one answer, two consumers: the auto-open path */


export const WRITE_TOOLS: ReadonlySet<string> = new Set(['write', 'edit', 'modify']);

/** Statuses where the write actually landed. A failure did not land and a running call has not */
export const LANDED: ReadonlySet<string> = new Set(['success', 'warning']);

/** Real 自己的运行记录：写盘了，但不是交付给用户的东西。 */
const INTERNAL_NAMES = new Set(['memory.md', 'design-memory.md']);
/** 任务目录里的中间层。`artifacts/` 与 `docs/` 是成果目录，**不**在此列。 */
const INTERNAL_DIRS = new Set(['attachments', 'scripts', 'cache', 'longterm']);

/**
 * 「这轮产出了什么能交付的东西」——把系统记账从产物里剔掉。
 *
 * 旧规则只看「写工具 + 落盘成功」，于是后端每轮更新的 MEMORY.md、worklog、
 * 外核镜像、附件与中间脚本全被当成产物：回复下面挂一张 MEMORY.md 大卡片，
 * 右侧栏还被自动打开一次。产物面板回答的是「用户要的东西在哪」，
 * 不是「后端动过哪些文件」——这两件事必须分开，否则真正生成的图 / HTML
 * 会被一张记账卡片挤下去。
 *
 * 放在 writeTools.ts 是因为它与 WRITE_TOOLS / LANDED 同属一条判定链，
 * 且不依赖任何 store；dock 的多个面板与回复内产物块共用这一份，避免各写一套。
 */
export function isDeliverableArtifact(path: string): boolean {
  const segs = path.replace(/\\/g, '/').split('/').filter(Boolean);
  const name = (segs[segs.length - 1] ?? '').toLowerCase();
  if (!name) return false;
  if (INTERNAL_NAMES.has(name)) return false;
  if (/^worklog-.*\.md$/.test(name)) return false;
  if (/\.(log|tmp|bak|pyc|lock)$/.test(name)) return false;
  return !segs.slice(0, -1).some((s) => INTERNAL_DIRS.has(s.toLowerCase()));
}
