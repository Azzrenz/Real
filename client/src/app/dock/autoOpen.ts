import { openInDock } from '../../shared/lib/openInDock';
import { LANDED, WRITE_TOOLS } from '../../shared/lib/writeTools';

/**
 * 自动打开的档位 —— 数字越小越优先，`0` 表示「不自动打开」。
 *
 * 只有右侧栏（`FilePreview`）能自己渲染的类型才进这张表：网页 / 文档 / PDF / 图片 / 纯文本。
 *
 * 代码（rs / ts / py …）**不进**——每轮自动弹一个编辑器纯属噪声，改代码该去文件树看。
 * JSON / YAML / XML 同样不进：它们在侧栏走的是 Monaco 编辑视图，属于「代码」不是产物。
 * 视频、音频、Office 文档也不进：侧栏放不下或渲染不了，留给产物面板点开。
 */
const RANK: Readonly<Record<string, number>> = {
  html: 1, htm: 1,
  md: 2, markdown: 2,
  pdf: 3,
  png: 4, jpg: 4, jpeg: 4, gif: 4, webp: 4, svg: 4, bmp: 4,
  txt: 5, csv: 5, tsv: 5,
};

/** 每个 (会话, 回合) 已经自动开到哪一档 —— 回合由 `Round.seq` 标识。 */
const roundOpens = new Map<string, number>();
/** 上限：回合无限增长，Map 得有边。超了从最早的开始丢（Map 保持插入顺序）。 */
const MAX_ROUNDS = 400;

function prune(): void {
  if (roundOpens.size <= MAX_ROUNDS) return;
  let drop = roundOpens.size - MAX_ROUNDS;
  for (const key of roundOpens.keys()) {
    if (drop-- <= 0) break;
    roundOpens.delete(key);
  }
}

/**
 * 产物落盘 → 送右侧栏打开（网页 / 文档 / PDF / 图片 / 文本，代码除外）。
 *
 * **一轮只开一次，且只被更高档位顶替**：先出图后出 md，md 会把侧栏抢过去，
 * 最终停在用户最想看的那个；同档位的第二个文件不再折腾侧栏。
 *
 * 不抢焦点（`focus: false`）：侧栏是独立系统窗口，运行中把它拽到前面会打断用户正在打的字。
 * 回放历史时不触发（判断在 `handlers/tool.ts` 的 `replaying` 上），所以切任务、重启
 * 都不会让侧栏自己弹出来。
 */
export function autoOpenArtifact(
  sessionId: string,
  roundSeq: number,
  tool: string,
  status: string,
  path?: string,
): void {
  if (!path || !WRITE_TOOLS.has(tool) || !LANDED.has(status)) return;
  const ext = path.split('.').pop()?.toLowerCase() ?? '';
  const rank = RANK[ext] ?? 0;
  if (rank === 0) return;

  const key = `${sessionId}::${roundSeq}`;
  const opened = roundOpens.get(key);
  if (opened !== undefined && opened >= rank) return;
  roundOpens.set(key, rank);
  prune();

  // 静默失败：自动打开是「顺手」，文件已被移走/删除不该弹一条红 toast 打扰用户。
  void openInDock(path, { focus: false, silent: true });
}
