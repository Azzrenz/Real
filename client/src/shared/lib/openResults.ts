import { invoke } from '@tauri-apps/api/core';
import { t } from '../i18n';
import { useToastStore } from '../store/toastStore';
import { openPathExternal } from './openExternal';
import { useDockPanel } from '../../app/dock/dockPanelStore';

/** 结果区预览不了的类型：直接交给系统里管它的程序。
 *  Office / 压缩包 / 视频都是二进制，送进文本预览只会显示乱码或"打不开"。
 *  音频（wav / mp3 / flac …）留在结果区接：FilePreview 有专门的媒体分支，
 *  且产物页要能在右侧列出波形文件，交给系统程序就绕过了整个产物链路。 */
const SYSTEM_OPEN_EXT = new Set([
  'doc', 'docx', 'xls', 'xlsx', 'ppt', 'pptx', 'odt', 'ods', 'odp', 'rtf',
  'zip', '7z', 'rar', 'gz', 'tar',
  'mp4', 'mov', 'avi', 'mkv',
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

/** 把文件送进主界面里的结果区（用户主动点文件时调用）。
 *
 *  结果区是主界面的 flex 兄弟：用户点开的文件进结果区、登记成预览页签并展开。
 *  没有任何自动登记：页签只来自用户的点击，重启/回放不会把旧预览页签带回来。
 */
export async function openInResults(path: string): Promise<void> {
  const target = path.trim();
  if (!target) return;
  try {
    const abs = await resolveLocalPath(target);
    const ext = abs.split('.').pop()?.toLowerCase() ?? '';
    // 预览不了的类型交给系统程序，别让用户在结果区里看乱码。
    if (SYSTEM_OPEN_EXT.has(ext)) {
      await openPathExternal(abs);
      return;
    }
    useDockPanel.getState().openFile(abs);
  } catch (e) {
    useToastStore.getState().show(t('无法在结果区打开：{err}', { err: String(e) }), 'error');
  }
}
