import { invoke } from '@tauri-apps/api/core';
import { t } from '../i18n';
import { useToastStore } from '../store/toastStore';
import { openPathExternal } from './openExternal';

/** 侧栏预览不了的类型：直接交给系统里管它的程序。
 *  Office / 压缩包 / 音视频都是二进制，送进文本预览只会显示乱码或"打不开"。 */
const SYSTEM_OPEN_EXT = new Set([
  'doc', 'docx', 'xls', 'xlsx', 'ppt', 'pptx', 'odt', 'ods', 'odp', 'rtf',
  'zip', '7z', 'rar', 'gz', 'tar',
  'mp4', 'mov', 'avi', 'mkv', 'mp3', 'wav', 'flac',
]);

/** 绝对路径：盘符（`D:\` / `D:/`）、UNC（`\\host\share`）、或 POSIX 根（`/…`）。 */
export function isAbsolutePath(p: string): boolean {
  const v = p.trim();
  return /^[A-Za-z]:[\\/]/.test(v) || v.startsWith('\\\\') || v.startsWith('/');
}

/** 把回复里写的路径变成能打开的绝对路径。
 *
 *  模型在正文里写的基本都是**相对路径**（`spec/waves.sketch.json`）——按工作区根拼接，
 *  与它当时动手的目录一致。取不到工作区时原样返回，交给下游报错，别在这里猜。 */
export async function resolveLocalPath(path: string): Promise<string> {
  const v = path.trim();
  if (!v || isAbsolutePath(v)) return v;
  try {
    const root = await invoke<string>('workspace_root');
    const base = (root ?? '').trim().replace(/[\\/]+$/, '');
    if (!base) return v;
    return `${base}/${v.replace(/^[\\/]+/, '')}`;
  } catch {
    return v;
  }
}

/** Send a file to the right-dock panel and open it there.
 *
 *  Failures are surfaced rather than swallowed. The first version ended in
 *  `.catch(() => undefined)`, which made a path that does not exist look exactly like a path the
 *  app never recognised at all -- the user clicks, nothing happens, and there is no way to tell
 *  which of the two it was.
 *
 *  `focus: false` shows the dock without pulling it in front. Auto-open uses it: the dock is a
 *  separate OS window, and yanking it forward mid-run interrupts whatever the user is typing or
 *  reading. A click on a path keeps the default -- that one asked for it. */
export async function openInDock(
  path: string,
  opts?: { focus?: boolean; silent?: boolean },
): Promise<void> {
  const target = path.trim();
  if (!target) return;
  try {
    const abs = await resolveLocalPath(target);
    const ext = abs.split('.').pop()?.toLowerCase() ?? '';
    // 预览不了的类型交给系统程序，别让用户在侧栏里看乱码。
    if (SYSTEM_OPEN_EXT.has(ext)) {
      await openPathExternal(abs);
      return;
    }
    await invoke('open_dock_window', { path: abs, focus: opts?.focus ?? true });
  } catch (e) {
    // 自动打开是「顺手」：静默模式下失败不该弹红 toast 打扰用户（文件可能已被移走）。
    if (opts?.silent) return;
    useToastStore.getState().show(t('无法在右侧栏打开：{err}', { err: String(e) }), 'error');
  }
}
