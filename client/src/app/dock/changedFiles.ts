import { isDeliverableArtifact, LANDED, WRITE_TOOLS } from '../../shared/lib/writeTools';
import { fileKindGroup } from '../../shared/ui/FileIcon';

/** 一轮里真正写盘的文件，供结果区的产物 / 网页 / 变更三页共用。 */
export interface ChangedFile {
  path: string;
  name: string;
  tool: string;
  /** 落盘时间（ISO，直接取工具卡片），用于排序和"更早"折叠。 */
  at?: string;
  /** 没有时间戳时的兜底顺序。 */
  step: number;
}

interface NodeShape {
  type?: string;
  name?: string;
  path?: string;
  status?: string;
  startedAt?: string;
}

/**
 * 同一路径只保留最后一次落盘：结果区回答的是"现在有什么"，不是每次写入的流水账，
 * 旧写入不该占着位置、也不该带着旧时间戳。
 */
export function collectChangedFiles(nodes: NodeShape[]): ChangedFile[] {
  const byPath = new Map<string, ChangedFile>();
  let step = 0;
  for (const n of nodes) {
    step += 1;
    if (n?.type !== 'tool' || !n.name || !n.path) continue;
    if (!WRITE_TOOLS.has(n.name) || !LANDED.has(n.status ?? '')) continue;
    byPath.set(n.path, {
      path: n.path,
      name: baseName(n.path),
      tool: n.name,
      at: n.startedAt,
      step,
    });
  }
  return [...byPath.values()].sort((a, b) => {
    const ta = a.at ? Date.parse(a.at) : Number.NaN;
    const tb = b.at ? Date.parse(b.at) : Number.NaN;
    if (!Number.isNaN(ta) && !Number.isNaN(tb) && ta !== tb) return tb - ta;
    return b.step - a.step;
  });
}

/** 产物页与消息里的产物条共用这一条判定：源码和系统记账都不算交付物。 */
export function isDeliverableResult(path: string): boolean {
  return fileKindGroup(path) !== 'code' && isDeliverableArtifact(path);
}

/** 直接给出可交付产物，省得每处调用都重复同一段过滤。 */
export function collectDeliverables(nodes: NodeShape[]): ChangedFile[] {
  return collectChangedFiles(nodes).filter((f) => isDeliverableResult(f.path));
}

function baseName(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? path;
}
