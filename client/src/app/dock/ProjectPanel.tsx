import { useCallback, useEffect, useMemo, useState } from 'react';
import { useT } from '../../shared/i18n';
import { cognitionApi, type CognitionView } from '../../services/domains/cognition';
import { useChatStore } from '../../features/chat/store/chatStore';
import { useSessionStore } from '../../features/sessions/store/sessionStore';
import { Icon } from '../../shared/ui/icons';
import { useToastStore } from '../../shared/store/toastStore';
import { http } from '../../services/http';
import { EP } from '../../services/endpoints';
import { ExperiencePanel } from './ExperiencePanel';

/**
 * 结果区「项目」页：这个项目现在到哪一步、接下来做什么。
 *
 * 三件事刻意做成这样：
 * 1. **三段可编辑、一段只读**。「最近做完」是每轮自动追加的事实流水，接口也拒收它的写入，
 *    所以这里只展示 —— 手改会把"记录"变成"叙述"，那就没法再信了。
 * 2. **保存走接口**，不是手改 Markdown：整文件覆盖会把自动段冲掉，这是之前那个坑。
 * 3. **本轮一结束就刷新**：干完活抬头就能看见新的"最近做完"，不用手动刷。
 */
export function ProjectPanel() {
  const t = useT();
  const sessionId = useSessionStore((s) => s.currentId ?? '');
  const terminalSeq = useChatStore((s) => (sessionId ? s.terminalSeq[sessionId] : undefined));

  const [view, setView] = useState<CognitionView | null>(null);
  const [stage, setStage] = useState('');
  const [nextText, setNextText] = useState('');
  const [rulesText, setRulesText] = useState('');
  const [err, setErr] = useState('');
  const [saving, setSaving] = useState(false);
  // 项目总纲（<工作区>/.real/PROJECT.md）：属于项目组的常驻流程/约定，每轮自动注入。
  const [rulesDoc, setRulesDoc] = useState('');
  const [rulesSaved, setRulesSaved] = useState('');
  const [rulesPath, setRulesPath] = useState('');
  const [rulesSaving, setRulesSaving] = useState(false);

  const loadRules = useCallback(async () => {
    if (!sessionId) return;
    try {
      const v = await http.get<{ path: string; text: string }>(EP.projectRules.get(sessionId));
      setRulesDoc(v.text);
      setRulesSaved(v.text);
      setRulesPath(v.path);
    } catch {
      // 还没有工作区的会话读不到总纲：静默留空，不打断项目进度面板。
    }
  }, [sessionId]);

  const load = useCallback(async () => {
    if (!sessionId) return;
    try {
      const v = await cognitionApi.get(sessionId);
      setView(v);
      setStage(v.stage);
      setNextText(v.next.join('\n'));
      setRulesText(v.rules.join('\n'));
      setErr('');
    } catch (e) {
      setErr((e as Error).message);
      setView(null);
    }
  }, [sessionId]);

  useEffect(() => {
    void load();
    void loadRules();
  }, [load, loadRules, terminalSeq]);

  const dirty = useMemo(() => {
    if (!view) return false;
    return (
      stage.trim() !== view.stage.trim() ||
      toLines(nextText).join('\n') !== view.next.join('\n') ||
      toLines(rulesText).join('\n') !== view.rules.join('\n')
    );
  }, [view, stage, nextText, rulesText]);

  const rebase = async () => {
    if (!sessionId) return;
    try {
      const v = await cognitionApi.rebase(sessionId);
      setView(v);
    } catch (e) {
      useToastStore.getState().show((e as Error).message, 'error');
    }
  };

  const save = async () => {
    if (!sessionId || saving) return;
    setSaving(true);
    try {
      const v = await cognitionApi.put({
        session_id: sessionId,
        stage: stage.trim(),
        next: toLines(nextText),
        rules: toLines(rulesText),
      });
      setView(v);
      setStage(v.stage);
      setNextText(v.next.join('\n'));
      setRulesText(v.rules.join('\n'));
      useToastStore.getState().show(t('已保存'), 'ok');
    } catch (e) {
      useToastStore.getState().show((e as Error).message || t('保存失败'), 'error');
    } finally {
      setSaving(false);
    }
  };

  const rulesDirty = rulesDoc !== rulesSaved;

  const saveRules = async () => {
    if (!sessionId || rulesSaving) return;
    setRulesSaving(true);
    try {
      const v = await http.put<{ path: string; text: string }>(EP.projectRules.put(), {
        session_id: sessionId,
        text: rulesDoc,
      });
      setRulesDoc(v.text);
      setRulesSaved(v.text);
      setRulesPath(v.path);
      useToastStore.getState().show(t('项目总纲已保存（之后在本项目里每轮自动注入）'), 'ok');
    } catch (e) {
      useToastStore.getState().show((e as Error).message || t('保存失败'), 'error');
    } finally {
      setRulesSaving(false);
    }
  };

  if (!sessionId) {
    return <p className="dock-msg">{t('先选一个任务')}</p>;
  }
  if (err) {
    return <p className="dock-msg">{err}</p>;
  }
  if (!view) {
    return <p className="dock-msg">{t('读取中…')}</p>;
  }

  return (
    <div className="panel-pad cog-panel">
      <div className="panel-head">
        <Icon name="target" size={13} />
        <span className="panel-head-title">{t('项目进度')}</span>
        <button
          type="button"
          className="cog-mini"
          onClick={() => void load()}
          title={t('刷新')}
          aria-label={t('刷新')}
        >
          <Icon name="refresh" size={12} />
        </button>
      </div>
      <p className="cog-path" title={view.path}>{view.path}</p>

      {view.stale.length > 0 && (
        <div className="cog-stale">
          <div className="cog-stale-head">
            ⚠ {t('{n} 条可能过期：它引用的文件改过了', { n: view.stale.length })}
          </div>
          <ul className="cog-stale-list">
            {view.stale.map((st) => (
              <li key={`${st.path}-${st.text}`} className="cog-stale-row">
                <span className="cog-stale-text">{st.text}</span>
                <span className="cog-stale-path" title={st.path}>
                  {st.reason === 'missing' ? t('文件已不存在') : st.path.split(/[\\/]/).pop()}
                </span>
              </li>
            ))}
          </ul>
          <button type="button" className="cog-rebase" onClick={() => void rebase()}>
            {t('我看过了，按当前代码刷新')}
          </button>
        </div>
      )}

      <label className="cog-field">
        <span className="cog-label">{t('现在到哪一步')}</span>
        <textarea
          className="cog-input"
          rows={2}
          value={stage}
          placeholder={t('一句话：现在处于哪个阶段')}
          onChange={(e) => setStage(e.target.value)}
        />
      </label>

      <label className="cog-field">
        <span className="cog-label">{t('接下来')}</span>
        <textarea
          className="cog-input"
          rows={3}
          value={nextText}
          placeholder={t('一行一件；最多四件')}
          onChange={(e) => setNextText(e.target.value)}
        />
      </label>

      <label className="cog-field">
        <span className="cog-label">{t('规矩与坑')}</span>
        <textarea
          className="cog-input"
          rows={4}
          value={rulesText}
          placeholder={t('一行一条：不能违反的约束 / 试过失败的做法')}
          onChange={(e) => setRulesText(e.target.value)}
        />
      </label>

      <div className="cog-actions">
        <button type="button" className="btn sm" disabled={!dirty || saving} onClick={() => void save()}>
          {saving ? t('保存中…') : t('保存')}
        </button>
        {dirty && <span className="cog-hint">{t('有改动未保存')}</span>}
      </div>

      <div className="panel-head">
        <Icon name="target" size={13} />
        <span className="panel-head-title">{t('项目总纲（常驻，每轮自动注入）')}</span>
        <button
          type="button"
          className="cog-mini"
          onClick={() => void loadRules()}
          title={t('刷新')}
          aria-label={t('刷新')}
        >
          <Icon name="refresh" size={12} />
        </button>
      </div>
      {rulesPath && <p className="cog-path" title={rulesPath}>{rulesPath}</p>}
      <label className="cog-field">
        <span className="cog-label">{t('这个项目组该怎么干（流程 / 约定 / 踩过的坑）')}</span>
        <textarea
          className="cog-input"
          rows={7}
          value={rulesDoc}
          placeholder={t('按小节写，一行一条：开发验证流程、契约、约定；保存后在该项目里每轮自动注入，不用调技能或读文件')}
          onChange={(e) => setRulesDoc(e.target.value)}
        />
      </label>
      <div className="cog-actions">
        <button type="button" className="btn sm" disabled={!rulesDirty || rulesSaving} onClick={() => void saveRules()}>
          {rulesSaving ? t('保存中…') : t('保存总纲')}
        </button>
        {rulesDirty && <span className="cog-hint">{t('有改动未保存')}</span>}
      </div>

      <ExperiencePanel />

      <div className="panel-sub">{t('最近做完（每轮自动记录）')}</div>
      {view.recent.length === 0 ? (
        <p className="dock-msg">{t('这一轮跑完就会出现在这里')}</p>
      ) : (
        <ul className="art-list">
          {view.recent.map((line, i) => (
            <li key={`${i}-${line}`}>
              <div className="cog-recent">
                <span className="file-dot" data-ext="md" aria-hidden />
                <span className="cog-recent-text">{line}</span>
              </div>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** 多行文本 → 条目数组：去空行、去重、按行序。 */
function toLines(text: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of text.split('\n')) {
    const line = raw.trim();
    if (!line || seen.has(line)) continue;
    seen.add(line);
    out.push(line);
  }
  return out;
}
