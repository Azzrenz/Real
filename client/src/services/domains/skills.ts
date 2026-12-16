
import { http } from '../http';

export interface SkillEntry {
  name: string;
  description: string;
  category?: string;
  outline?: string[];
  /** Body lead paragraph (between the H1 and the first section), for the detail card. */
  summary?: string;
  /** 装上但可以关掉；关掉 = 不注入、不进技能索引，文件不动。 */
  enabled?: boolean;
}

export interface MarketItem {
  name: string;
  version: string;
  summary: string;
  source: string;
  sha256: string;
  permissions: { read: string[]; write: string[]; run: boolean; net: boolean };
  /** 后端拼好的一句话权限摘要，直接显示即可 */
  permission_text: string;
  installed: boolean;
  enabled: boolean;
}

/** 本地包「只审不装」的结果：确认弹窗里摊给用户看的那几行。 */
export interface LocalPreview {
  ok: boolean;
  name: string;
  version: string;
  summary: string;
  sha256: string;
  permissions: MarketItem['permissions'];
  permission_text: string;
}

/** 把用户选的文件搬到本机服务端。分块拼字符串，避免大包把调用栈撑爆。 */
export async function fileToBase64(file: File): Promise<string> {
  const buf = new Uint8Array(await file.arrayBuffer());
  const CHUNK = 0x8000;
  let s = '';
  for (let i = 0; i < buf.length; i += CHUNK) {
    s += String.fromCharCode(...buf.subarray(i, i + CHUNK));
  }
  return btoa(s);
}

/** 导入一份 SKILL.md：已有 frontmatter 就拆出来，没有就用一级标题和首段。
 *  后端 create 会自己重写 frontmatter，所以这里必须先把旧的剥掉，否则会写两遍。 */
export function skillFromMarkdown(
  raw: string,
  filename: string,
): { name: string; description: string; prompt: string; category?: string } {
  let body = raw.replace(/^\uFEFF/, '');
  let name = '';
  let description = '';
  let category: string | undefined;
  if (body.startsWith('---')) {
    const end = body.indexOf('\n---', 3);
    if (end > 0) {
      for (const line of body.slice(3, end).split('\n')) {
        const m = /^(name|description|category):\s*(.*)$/.exec(line.trim());
        if (!m) continue;
        if (m[1] === 'name') name = m[2].trim();
        else if (m[1] === 'description') description = m[2].trim();
        else if (m[1] === 'category') category = m[2].trim() || undefined;
      }
      body = body.slice(end + 4).replace(/^\s*\n/, '');
    }
  }
  if (!name) {
    name = body.match(/^#\s+(.+)$/m)?.[1]?.trim() || filename.replace(/\.md$/i, '');
  }
  if (!description) {
    description =
      body
        .split(/\n\s*\n/)
        .map((s) => s.trim())
        .find((s) => s && !s.startsWith('#') && !s.startsWith('---'))
        ?.slice(0, 120) || '';
  }
  return { name, description, prompt: body.trim(), category };
}

export const skillsApi = {
  list: () => http.get<{ skills: SkillEntry[] }>('/api/skills'),

  create: (name: string, description: string, prompt: string, category?: string) =>
    http.post<{ ok: boolean; name: string }>('/api/skills', {
      name,
      description,
      prompt,
      category: category?.trim() || undefined,
    }),

  remove: (name: string) =>
    http.delete<{ ok: boolean }>(`/api/skills/${encodeURIComponent(name)}`),

  rename: (name: string, newName: string) =>
    http.post<{ ok: boolean; name: string }>(
      `/api/skills/${encodeURIComponent(name)}/rename`,
      { new_name: newName },
    ),

  /** Raw SKILL.md text, for the standalone detail window. */
  raw: (name: string) =>
    http.get<{ name: string; text: string }>(`/api/skills/${encodeURIComponent(name)}/raw`),

  openDir: (name: string) =>
    http.post<{ ok: boolean; path: string }>(`/api/skills/${encodeURIComponent(name)}/open`, {}),

  /** 技能市场索引（可配 REAL_SKILL_MARKET_URL 或 data/skills/market.json） */
  market: () =>
    http.get<{
      source: string;
      hint: string;
      market_path?: string;
      skills_root?: string;
      items: MarketItem[];
    }>('/api/skills/market'),

  /** 选了本地 zip：先看权限和校验和，一个字节都不落盘。 */
  inspectLocal: (bytesBase64: string) =>
    http.post<LocalPreview>('/api/skills/inspect-local', { bytes_base64: bytesBase64 }),

  /**
   * 安装：必须有 sha256，且必须显式确认权限。
   * `confirm_permissions` 不是走过场 —— 服务端会拒掉没确认的调用。
   */
  install: (p: { url?: string; path?: string; sha256: string; name?: string }) =>
    http.post<{ ok: boolean; name: string; version: string; permission_text: string }>(
      '/api/skills/install',
      { ...p, confirm_permissions: true },
    ),

  /** 本地包安装：服务端会重算校验和，确保「审过的那份」就是「装上的那份」。 */
  installLocal: (p: { bytesBase64: string; sha256: string; name?: string }) =>
    http.post<{ ok: boolean; name: string; version: string; permission_text: string }>(
      '/api/skills/install',
      {
        bytes_base64: p.bytesBase64,
        sha256: p.sha256,
        name: p.name,
        confirm_permissions: true,
      },
    ),

  setEnabled: (name: string, enabled: boolean) =>
    http.post<{ ok: boolean; name: string; enabled: boolean }>(
      `/api/skills/${encodeURIComponent(name)}/enabled`,
      { enabled },
    ),

  absorb: (p: { name: string; summary: string; evidence: string; category?: string; merge_into?: string }) =>
    http.post<{ ok: boolean; merged_into?: string; created?: string }>('/api/skills/absorb', {
      name: p.name,
      description: p.summary,
      prompt: `${p.summary}\n\n> 证据：${p.evidence}`,
      category: p.category?.trim() || undefined,
      merge_into: p.merge_into?.trim() || undefined,
    }),
};
