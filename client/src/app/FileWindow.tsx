import { openPathExternal } from '../shared/lib/openExternal';
import { FilePreview } from './FilePreview';
import './file-preview.css';

/**
 * 文件预览独立窗口（「⋯」→「在独立窗口打开」）。
 *
 * Rust 侧 open_file_window 建窗（原生标题栏），路径由初始化脚本注入后落到这里。
 * 同一路径复用同一窗口；正文就是一个 FilePreview，markdown 里的相对链接交给
 * 系统默认程序打开——独立窗口里没有右侧结果区，不引导用户去找不存在的面板。
 */
export function FileWindow({ path }: { path: string }) {
  return (
    <div className="fp-window">
      <FilePreview path={path} onOpenPath={(p) => void openPathExternal(p)} />
    </div>
  );
}
