import { useCallback, useEffect, useState } from 'react';
import { useT } from '../../shared/i18n';
import { http } from '../../services/http';
import { useTextMenu } from '../../shared/ui/TextContextMenu';

interface Item { id: string; text: string; triggers: string[]; source: string; hits: number; parent?: string | null; useful?: number; useless?: number; pinned?: boolean }
interface View { items: Item[]; candidates: Item[] }

/** 项目页里的经验树：层级展示 + 候选确认 + 手工添加。 */
export function ExperiencePanel() {
  const t = useT();
  const [v, setV] = useState<View>({ items: [], candidates: [] });
  const [text, setText] = useState('');
  const [triggers, setTriggers] = useState('');
  const [parent, setParent] = useState('');
  const { textMenu, openTextMenu } = useTextMenu();

  const load = useCallback(() => {
    void http.get<View>('/api/experience').then(setV).catch(() => undefined);
  }, []);
  useEffect(load, [load]);

  const act = async (body: Record<string, unknown>) => {
    await http.put('/api/experience', body);
    setText(''); setTriggers(''); setParent('');
    load();
  };
  const depth = (it: Item): number => {
    let d = 0; let p = it.parent;
    while (p && d < 12) { d += 1; p = v.items.find((x) => x.id === p)?.parent ?? null; }
    return d;
  };

  return (
    <div className="exp-panel">
      <div className="panel-sub">{t('经验树（命中才注入）')}</div>
      {v.items.length === 0 && <p className="dock-msg">{t('还没有经验条目')}</p>}
      {v.items.map((it) => (
        <div
          key={it.id}
          className="exp-row"
          style={{ paddingLeft: depth(it) * 12 }}
          onContextMenu={(e) => openTextMenu(e, [
            { label: '复制经验内容', icon: 'copy', run: () => void navigator.clipboard.writeText(it.text) },
            { label: it.pinned ? '取消常驻' : '设为常驻（每轮直接注入）', run: () => void act({ action: 'pin', id: it.id, pinned: !it.pinned }) },
            { label: '这条有用', icon: 'check', run: () => void act({ action: 'useful', id: it.id }) },
            { label: '这条没用', icon: 'x', run: () => void act({ action: 'useless', id: it.id }) },
            { label: '删除', icon: 'x', danger: true, separatorBefore: true, run: () => void act({ action: 'remove', id: it.id }) },
          ])}
        >
          <span className="exp-mark">└</span>
          {it.pinned && <span className="exp-pin" title={t('常驻：每轮直接注入，不靠触发词')}>{t('常驻')}</span>}
          <span className="exp-text" title={`${it.triggers.join(' / ')} · ${it.source}`}>{it.text}</span>
          <span className="exp-hits" title={t('命中 {n} 次 · 有用 {u} · 没用 {b}', { n: String(it.hits), u: String(it.useful ?? 0), b: String(it.useless ?? 0) })}>{it.hits}</span>
          <button type="button" className="cog-mini" title={it.pinned ? t('取消常驻') : t('设为常驻（每轮直接注入）')} onClick={() => void act({ action: 'pin', id: it.id, pinned: !it.pinned })}>{it.pinned ? '★' : '☆'}</button>
          <button type="button" className="cog-mini" title={t('这条提醒有用')} onClick={() => void act({ action: 'useful', id: it.id })}>↑</button>
          <button type="button" className="cog-mini" title={t('这条提醒没用（之后不再注入）')} onClick={() => void act({ action: 'useless', id: it.id })}>↓</button>
          <button type="button" className="cog-mini" title={t('删除')} onClick={() => void act({ action: 'remove', id: it.id })}>×</button>
        </div>
      ))}
      {v.candidates.length > 0 && (
        <>
          <div className="panel-sub">{t('待确认的经验候选')}</div>
          {v.candidates.map((c) => (
            <div
              key={c.id}
              className="exp-row"
              onContextMenu={(e) => openTextMenu(e, [
                { label: '复制候选内容', icon: 'copy', run: () => void navigator.clipboard.writeText(c.text) },
                { label: '收进经验树', icon: 'check', run: () => void act({ action: 'accept', id: c.id }) },
                { label: '忽略', icon: 'x', run: () => void act({ action: 'reject', id: c.id }) },
              ])}
            >
              <span className="exp-text" title={c.triggers.join(' / ')}>{c.text}</span>
              <button type="button" className="cog-mini" title={t('收进经验树')} onClick={() => void act({ action: 'accept', id: c.id })}>✓</button>
              <button type="button" className="cog-mini" title={t('忽略')} onClick={() => void act({ action: 'reject', id: c.id })}>×</button>
            </div>
          ))}
        </>
      )}
      <div className="exp-add">
        <input className="cog-input" value={text} placeholder={t('经验内容（一句话）')} onChange={(e) => setText(e.target.value)} />
        <input className="cog-input" value={triggers} placeholder={t('触发词，逗号分隔')} onChange={(e) => setTriggers(e.target.value)} />
        <select className="cog-input" value={parent} onChange={(e) => setParent(e.target.value)}>
          <option value="">{t('根节点')}</option>
          {v.items.map((it) => <option key={it.id} value={it.id}>{it.text}</option>)}
        </select>
        <button type="button" className="btn sm" disabled={!text.trim() || !triggers.trim()}
          onClick={() => void act({ action: 'add', text, triggers: triggers.split(/[,，]/).map((x) => x.trim()).filter(Boolean), source: t('手工添加'), parent: parent || null })}>
          {t('添加经验')}
        </button>
      </div>
      {textMenu}
    </div>
  );
}
