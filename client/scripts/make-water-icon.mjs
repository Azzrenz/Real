/** 生成金色水滴品牌图标（位图）：标题栏 brand.png + Tauri 原生图标。
 *  与 icons.tsx 的 water SVG 同一路径，用 resvg 渲染，线条干净无锯齿。
 *  颜色取 --water 金 #c9a227。 */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { Resvg } from '@resvg/resvg-js';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const GOLD = '#c9a227';

// 与前端 water 图标逐字一致：24 网格 1.8 线宽的 droplet 路径。
const svg = (size) => `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none">
  <path d="M12 22a7 7 0 0 0 7-7c0-2-1-3.9-3-5.5s-3.5-4-4-6.5c-.5 2.5-2 4.9-4 6.5C6 11.1 5 13 5 15a7 7 0 0 0 7 7z"
        stroke="${GOLD}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
</svg>`;

const targets = {
  'src/shared/assets/brand.png': 512,
  'src-tauri/icons/icon.png': 512,
  'src-tauri/icons/32x32.png': 32,
  'src-tauri/icons/128x128.png': 128,
  'src-tauri/icons/128x128@2x.png': 256,
};
for (const [rel, size] of Object.entries(targets)) {
  const png = new Resvg(svg(size), { fitTo: { mode: 'width', value: size } }).render().asPng();
  fs.writeFileSync(path.join(ROOT, rel), png);
  console.log('wrote', rel, size);
}
// ICO 容器由 Python/PIL 从 256 PNG 打包（resvg 不写 ICO）。
