// 技能面板：用户自己就能加技能，不必先去命令行造一份索引。
//
// 两条界面约束：
// 1. **权限必须摊在安装按钮之前。** 不是点完再告诉你它要写整个盘 —— 那是告知，不是同意。
// 2. **启停只是开关，不删文件。** 界面上"停用"永远比"删除"更容易找到，
//    因为出问题时的降级路径应该是关掉，而不是"我先把文件删了再说"。
//
// 第三条是这一轮补的：**冷启动也必须有路可走**。市场索引默认为空，
// 所以「新建技能 / 导入本地 .md 或 .zip」放在最上面，不藏在某个任务页里。

import { useCallback, useEffect, useRef, useState } from 'react';
import './skills.css';
import { useT } from '../../shared/i18n';
import { useToastStore } from '../../shared/store/toastStore';
import { SkillDialog } from '../../app/SkillDialog';
import {
  skillsApi,
  fileToBase64,
  skillFromMarkdown,
  type LocalPreview,
  type MarketItem,
  type SkillEntry,
} from '../../services/domains/skills';

type Pending =
  | { kind: 'market'; item: MarketItem }
  | { kind: 'local'; preview: LocalPreview; bytes: string; filename: string };

/** `compact`：塞进工作台卡片时用（不自己滚、间距收一档） */
export function SkillsPanel({ compact = false }: { compact?: boolean }) {
  const t = useT();
  const toast = useToastStore((s) => s.show);
  const fileRef = useRef<HTMLInputElement | null>(null);
  const [skills, setSkills] = useState<SkillEntry[]>([]);
  const [market, setMarket] = useState<{
    source: string;
    hint: string;
    market_path?: string;
    skills_root?: string;
    items: MarketItem[];
  } | null>(null);
  const [busy, setBusy] = useState('');
  const [pending, setPending] = useState<Pending | null>(null);
  const [dialog, setDialog] = useState<'list' | 'add' | null>(null);

  const load = useCallback(async () => {
    const [list, mk] = await Promise.allSettled([skillsApi.list(), skillsApi.market()]);
    if (list.status === 'fulfilled') setSkills(list.value.skills ?? []);
    if (mk.status === 'fulfilled') setMarket(mk.value);
    else setMarket({ source: '', hint: String(mk.reason ?? ''), items: [] });
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const toggle = async (s: SkillEntry) => {
    const next = !(s.enabled ?? true);
    setBusy(s.name);
    // 乐观更新：开关是要立刻有反馈的东西
    setSkills((cur) => cur.map((x) => (x.name === s.name ? { ...x, enabled: next } : x)));
    try {
      await skillsApi.setEnabled(s.name, next);
    } catch (e) {
      setSkills((cur) => cur.map((x) => (x.name === s.name ? { ...x, enabled: !next } : x)));
      toast(e instanceof Error ? e.message : t('切换失败'), 'error');
    } finally {
      setBusy('');
    }
  };

  const install = async (p: Pending) => {
    setPending(null);
    const name = p.kind === 'market' ? p.item.name : p.preview.name;
    setBusy(name);
    try {
      if (p.kind === 'market') {
        await skillsApi.install({ url: p.item.source, sha256: p.item.sha256, name: p.item.name });
      } else {
        await skillsApi.installLocal({
          bytesBase64: p.bytes,
          sha256: p.preview.sha256,
          name: p.preview.name,
        });
      }
      toast(t('已装好「{name}」，聊天里输入 /{name} 调用', { name }), 'ok');
      await load();
    } catch (e) {
      toast(e instanceof Error ? e.message : t('安装失败'), 'error');
    } finally {
      setBusy('');
    }
  };

  const onFile = async (file: File | undefined) => {
    if (!file) return;
    const lower = file.name.toLowerCase();
    setBusy('import');
    try {
      if (lower.endsWith('.md')) {
        const s = skillFromMarkdown(await file.text(), file.name);
        if (!s.prompt.trim()) throw new Error(t('这个技能文件是空的'));
        await skillsApi.create(s.name, s.description, s.prompt, s.category);
        toast(t('已导入「{name}」，聊天里输入 /{name} 调用', { name: s.name }), 'ok');
        await load();
      } else if (lower.endsWith('.zip')) {
        // 先审后装：权限与校验和摊开给人看，服务端此时一个字节都不落盘
        const bytes = await fileToBase64(file);
        const preview = await skillsApi.inspectLocal(bytes);
        setPending({ kind: 'local', preview, bytes, filename: file.name });
      } else {
        throw new Error(t('只支持 .md 技能文件或 .zip 技能包'));
      }
    } catch (e) {
      toast(e instanceof Error ? e.message : t('导入失败'), 'error');
    } finally {
      setBusy('');
      if (fileRef.current) fileRef.current.value = '';
    }
  };

  const pendingName = pending
    ? pending.kind === 'market' ? pending.item.name : pending.preview.name
    : '';
  const pendingPerm = pending
    ? pending.kind === 'market' ? pending.item.permission_text : pending.preview.permission_text
    : '';
  const pendingSha = pending
    ? pending.kind === 'market' ? pending.item.sha256 : pending.preview.sha256
    : '';

  return (
    <div className={`sk${compact ? ' compact' : ''}`}>
      <div className="sk-actions">
        <button type="button" className="sk-btn primary" onClick={() => setDialog('add')}>
          {t('＋ 新建技能')}
        </button>
        <button
          type="button"
          className="sk-btn"
          disabled={busy === 'import'}
          onClick={() => fileRef.current?.click()}
        >
          {busy === 'import' ? t('读取中…') : t('导入 .md / .zip')}
        </button>
        <input
          ref={fileRef}
          type="file"
          accept=".md,.zip,text/markdown,application/zip"
          hidden
          onChange={(e) => void onFile(e.target.files?.[0])}
        />
        <span className="sk-actions-hint">{t('写一条，或把别人给的技能文件丢进来')}</span>
      </div>

      <section className="sk-sec">
        <div className="sk-head">
          {t('已装技能')}
          <span className="sk-count">{skills.length}</span>
        </div>
        {skills.length === 0 && (
          <div className="sk-empty">{t('还没有技能。点上面「新建技能」写一条，或导入一个 .md / .zip 文件。')}</div>
        )}
        {skills.map((s) => {
          const on = s.enabled ?? true;
          return (
            <div key={s.name} className={`sk-row${on ? '' : ' off'}`}>
              <div className="sk-row-main">
                {/* 名字与分类同一行：分类是名字的注脚，落到下一行就成了另一条信息 */}
                <span className="sk-title-row">
                  <span className="sk-name">{s.name}</span>
                  {s.category && <span className="sk-tag">{s.category}</span>}
                </span>
                <span className="sk-desc">{s.description}</span>
              </div>
              <button
                type="button"
                className={`sk-switch${on ? ' on' : ''}`}
                disabled={busy === s.name}
                onClick={() => void toggle(s)}
                title={on ? t('停用（不注入、不进索引，文件不动）') : t('启用')}
                aria-pressed={on}
              >
                <span className="sk-switch-dot" aria-hidden />
              </button>
            </div>
          );
        })}
      </section>

      <section className="sk-sec">
        <div className="sk-head">
          {t('技能市场')}
          {market?.source && <span className="sk-src" title={market.source}>{t('索引已连')}</span>}
        </div>
        {market && market.items.length === 0 && (
          <div className="sk-empty">
            <div>
              {market.source && market.hint
                ? market.hint
                : t('这台电脑还没接技能索引。不影响使用：上面就能新建或导入技能。')}
            </div>
            {market.market_path && (
              <>
                <div className="sk-empty-label">{t('以后想接索引，把 market.json 放在：')}</div>
                <code className="sk-path">{market.market_path}</code>
              </>
            )}
          </div>
        )}
        {market?.items.map((it) => (
          <div key={it.name} className="sk-row">
            <div className="sk-row-main">
              <span className="sk-name">
                {it.name}
                {it.version && <span className="sk-ver">v{it.version}</span>}
              </span>
              <span className="sk-desc">{it.summary}</span>
              <span className="sk-perm">{it.permission_text}</span>
            </div>
            {it.installed ? (
              <span className="sk-installed">{t('已装')}</span>
            ) : (
              <button
                type="button"
                className="sk-btn"
                disabled={busy === it.name || !it.source || !it.sha256}
                title={!it.source ? t('索引项没有下载地址') : t('查看权限并安装')}
                onClick={() => setPending({ kind: 'market', item: it })}
              >
                {busy === it.name ? t('安装中…') : t('安装')}
              </button>
            )}
          </div>
        ))}
      </section>

      {pending && (
        <div className="sk-confirm" role="dialog" aria-modal="true">
          <div className="sk-confirm-box">
            <div className="sk-confirm-title">{t('安装「{name}」', { name: pendingName })}</div>
            {pending.kind === 'local' && (
              <div className="sk-confirm-note">{t('来自本地文件：{file}', { file: pending.filename })}</div>
            )}
            <div className="sk-confirm-label">{t('这个技能会得到：')}</div>
            <div className="sk-confirm-perm">{pendingPerm}</div>
            <div className="sk-confirm-note">
              {t('技能正文会被注入提示词。写文件与执行命令的权限，等于把这两件事交给它写的流程。')}
            </div>
            <div className="sk-confirm-sha" title={pendingSha}>
              sha256 {pendingSha.slice(0, 16)}…
            </div>
            <div className="sk-confirm-foot">
              <button type="button" className="sk-btn" onClick={() => setPending(null)}>
                {t('取消')}
              </button>
              <button type="button" className="sk-btn primary" onClick={() => void install(pending)}>
                {t('确认安装')}
              </button>
            </div>
          </div>
        </div>
      )}

      {dialog && (
        <SkillDialog
          initialTab={dialog}
          onClose={() => {
            setDialog(null);
            void load();
          }}
        />
      )}
    </div>
  );
}
