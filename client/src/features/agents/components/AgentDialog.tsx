// Agent 卡的编辑窗。**卡是真相源**：这里存的就是 AGENT.md 原文，
// 后端先解析再落盘，解析不过就原样把错误回给这一屏 —— 不做"帮你修好"的静默降级。
//
// 停用与删除也放在这里：名册里只能「建」，不能「关」和「删」，用户就被自己建过的
// 身份困住了。删除要两次点击，因为它是这里唯一不可逆的动作。

import { useEffect, useRef, useState } from 'react';
import { useT } from '../../../shared/i18n';
import { agentsApi } from '../../../services/domains/agents';
import type { CardVersion } from '../../../services/contracts';
import { useAgentStore } from '../store/agentStore';

interface Props {
  /** 有 = 改这张卡；无 = 新建一个 Agent */
  agentId?: string;
  onClose: () => void;
}

type DiffLine = { kind: 'same' | 'add' | 'del'; text: string };

/**
 * 行级对照（LCS）。卡只有几十行，O(n·m) 足够；不做词级高亮——
 * 改人格时人要看的是"哪一整句被换了"，不是哪个字。
 */
function diffLines(before: string, after: string): DiffLine[] {
  const a = before.split('\n');
  const b = after.split('\n');
  const n = a.length;
  const m = b.length;
  const dp: number[][] = Array.from({ length: n + 1 }, () => new Array<number>(m + 1).fill(0));
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      dp[i][j] = a[i] === b[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
    }
  }
  const out: DiffLine[] = [];
  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (a[i] === b[j]) {
      out.push({ kind: 'same', text: a[i] });
      i++;
      j++;
    } else if (dp[i + 1][j] >= dp[i][j + 1]) {
      out.push({ kind: 'del', text: a[i] });
      i++;
    } else {
      out.push({ kind: 'add', text: b[j] });
      j++;
    }
  }
  while (i < n) out.push({ kind: 'del', text: a[i++] });
  while (j < m) out.push({ kind: 'add', text: b[j++] });
  return out;
}

function fmtStamp(stamp: string): string {
  // 2026-11-15T21-30-05.123Z → 11-15 21:30
  const m = stamp.match(/^(\d{4})-(\d{2})-(\d{2})T(\d{2})-(\d{2})/);
  return m ? `${m[2]}-${m[3]} ${m[4]}:${m[5]}` : stamp;
}

export function AgentDialog({ agentId, onClose }: Props) {
  const t = useT();
  const createAgent = useAgentStore((s) => s.createAgent);
  const saveCard = useAgentStore((s) => s.saveCard);
  const setDraft = useAgentStore((s) => s.setDraft);
  const setEnabled = useAgentStore((s) => s.setEnabled);
  const removeAgent = useAgentStore((s) => s.removeAgent);
  const agents = useAgentStore((s) => s.agents);
  const enabled = agentId ? agents.find((a) => a.id === agentId)?.enabled ?? true : true;

  const editing = !!agentId;
  const [raw, setRaw] = useState('');
  const [name, setName] = useState('');
  const [slug, setSlug] = useState('');
  const [role, setRole] = useState('');
  const [body, setBody] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(editing);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [tab, setTab] = useState<'edit' | 'history'>('edit');
  const [versions, setVersions] = useState<CardVersion[]>([]);
  const [histErr, setHistErr] = useState('');
  const [diff, setDiff] = useState<{ stamp: string; lines: DiffLine[] } | null>(null);
  const areaRef = useRef<HTMLTextAreaElement | null>(null);

  useEffect(() => {
    if (!agentId) return;
    let alive = true;
    void agentsApi
      .card(agentId)
      .then((doc) => {
        if (!alive) return;
        setRaw(doc.raw);
        setLoading(false);
        // 解析错误照样展示：人得先看见自己哪一行写错了
        if (doc.error) setError(doc.error);
      })
      .catch((e: unknown) => {
        if (!alive) return;
        setError(e instanceof Error ? e.message : String(e));
        setLoading(false);
      });
    return () => {
      alive = false;
    };
  }, [agentId]);

  const submit = async () => {
    setBusy(true);
    setError('');
    try {
      if (editing && agentId) {
        await saveCard(agentId, raw);
      } else {
        const id = await createAgent({
          id: slug.trim() || undefined,
          name: name.trim(),
          role: role.trim(),
          body: body.trim() || undefined,
        });
        setDraft(id);
      }
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const toggleEnabled = async () => {
    if (!agentId) return;
    try {
      await setEnabled(agentId, !enabled);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const doRemove = async () => {
    if (!agentId) return;
    if (!confirmDelete) {
      setConfirmDelete(true);
      return;
    }
    try {
      await removeAgent(agentId);
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setConfirmDelete(false);
    }
  };

  const canSubmit = editing ? raw.trim().length > 0 : name.trim().length > 0;

  const openHistory = async () => {
    if (!agentId) return;
    setTab('history');
    setDiff(null);
    setHistErr('');
    try {
      const r = await agentsApi.history(agentId);
      setVersions(r.versions ?? []);
    } catch (e) {
      setHistErr(e instanceof Error ? e.message : String(e));
    }
  };

  const viewVersion = async (stamp: string) => {
    if (!agentId) return;
    setHistErr('');
    try {
      const r = await agentsApi.historyItem(agentId, stamp);
      setDiff({ stamp, lines: diffLines(r.raw, raw) });
    } catch (e) {
      setHistErr(e instanceof Error ? e.message : String(e));
    }
  };

  return (
    <div className="confirm-overlay" onClick={onClose}>
      <div
        className="agent-dialog"
        role="dialog"
        aria-modal="true"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="agent-dialog-head">
          <span>{editing ? t('改这张卡') : t('新建 Agent')}</span>
          <button type="button" className="agent-dialog-x" onClick={onClose} aria-label={t('关闭')}>
            ×
          </button>
        </div>

        {loading ? (
          <div className="agent-dialog-body">{t('读取中…')}</div>
        ) : tab === 'history' ? (
          <div className="agent-dialog-body">
            <div className="agent-dialog-hint">
              {t('每次改卡前都会自动存一份旧版。点一个版本，看它和现在这版的差别。')}
            </div>
            {histErr && <div className="agent-dialog-error">{histErr}</div>}
            {versions.length === 0 && !histErr && (
              <div className="agent-dialog-hint">{t('还没有历史版本——这张卡还没改过。')}</div>
            )}
            <div className="agent-hist">
              {versions.map((v) => (
                <button
                  type="button"
                  key={v.stamp}
                  className={'agent-hist-row' + (diff?.stamp === v.stamp ? ' is-active' : '')}
                  onClick={() => void viewVersion(v.stamp)}
                >
                  <span className="agent-hist-time">{fmtStamp(v.stamp)}</span>
                  <span className="agent-hist-size">{v.bytes} B</span>
                </button>
              ))}
            </div>
            {diff && (
              <div className="agent-diff" role="region" aria-label={t('与当前版本的差别')}>
                <div className="agent-diff-head">
                  {t('{t} 那版 → 现在', { t: fmtStamp(diff.stamp) })}
                  <span className="agent-diff-legend">
                    <span className="agent-diff-add-k">+ {t('新增')}</span>
                    <span className="agent-diff-del-k">− {t('删去')}</span>
                  </span>
                </div>
                <pre className="agent-diff-body">
                  {diff.lines.map((l, i) => (
                    <div key={i} className={'agent-diff-line is-' + l.kind}>
                      {l.kind === 'add' ? '+ ' : l.kind === 'del' ? '− ' : '  '}
                      {l.text || ' '}
                    </div>
                  ))}
                </pre>
              </div>
            )}
          </div>
        ) : editing ? (
          <div className="agent-dialog-body">
            <div className="agent-dialog-hint">
              {t('这段就是 AGENT.md 原文。frontmatter 之后必须有 <!-- #card -->，正文 800 字以内。')}
            </div>
            <textarea
              ref={areaRef}
              className="agent-card-input"
              value={raw}
              spellCheck={false}
              onChange={(e) => setRaw(e.target.value)}
            />
          </div>
        ) : (
          <div className="agent-dialog-body">
            <label className="agent-field">
              <span>{t('名字')}</span>
              <input value={name} onChange={(e) => setName(e.target.value)} placeholder={t('阿罗')} autoFocus />
            </label>
            <label className="agent-field">
              <span>{t('id（可选，目录名）')}</span>
              <input
                value={slug}
                onChange={(e) => setSlug(e.target.value)}
                placeholder="aluo"
                spellCheck={false}
              />
            </label>
            <label className="agent-field">
              <span>{t('职责（一句话）')}</span>
              <input value={role} onChange={(e) => setRole(e.target.value)} placeholder={t('管资料整理与归档')} />
            </label>
            <label className="agent-field">
              <span>{t('人格正文（可留空，建完再改）')}</span>
              <textarea
                className="agent-body-input"
                value={body}
                onChange={(e) => setBody(e.target.value)}
                placeholder={t('你只管一件事……遇到什么活该拒绝，说清楚。')}
              />
            </label>
            <div className="agent-dialog-hint">
              {t('中文名派生不出合法 id（会变成空），所以中文名请显式填一个英文 id。')}
            </div>
          </div>
        )}

        {error && <div className="agent-dialog-error">{error}</div>}

        <div className="agent-dialog-foot">
          {tab === 'history' ? (
            <>
              <button type="button" className="btn ghost sm" onClick={() => setTab('edit')}>
                {t('回到编辑')}
              </button>
              <span className="agent-dialog-foot-spacer" />
              <button type="button" className="btn" onClick={onClose}>
                {t('关闭')}
              </button>
            </>
          ) : (
            <>
              {editing && agentId && (
                <>
                  <button type="button" className="btn ghost sm" onClick={() => void openHistory()}>
                    {t('修订史')}
                  </button>
                  <button type="button" className="btn ghost sm" onClick={() => void toggleEnabled()}>
                    {enabled ? t('停用') : t('启用')}
                  </button>
                  <button type="button" className="btn ghost sm" onClick={() => void doRemove()}>
                    {confirmDelete ? t('再点一次确认删除') : t('删除')}
                  </button>
                </>
              )}
              <span className="agent-dialog-foot-spacer" />
              <button type="button" className="btn" onClick={onClose}>
                {t('取消')}
              </button>
              <button
                type="button"
                className="btn primary"
                disabled={busy || !canSubmit}
                onClick={() => void submit()}
              >
                {busy ? t('保存中…') : t('保存')}
              </button>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
