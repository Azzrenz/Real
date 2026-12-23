
import { useEffect, useState } from 'react';
import { memoryApi } from '../../../services/domains/memory';
import type { FactsView, MemoryRow, MemoryStats, Persona, PreferenceRow } from '../../../services/contracts';
import { useSessionStore } from '../../sessions/store/sessionStore';
import { Icon } from '../../../shared/ui/icons';
import { useT } from '../../../shared/i18n';

const EMPTY_PERSONA: Persona = { identity: '', needs: '', principles: '' };

export function MemoryManager() {
  const t = useT();
  const [persona, setPersona] = useState<Persona>(EMPTY_PERSONA);
  const [themes, setThemes] = useState<MemoryRow[]>([]);
  const [prefs, setPrefs] = useState<PreferenceRow[]>([]);
  const [stats, setStats] = useState<MemoryStats | null>(null);
  const [factsView, setFactsView] = useState<FactsView | null>(null);
  const [startingRalph, setStartingRalph] = useState(false);
  const currentId = useSessionStore((st) => st.currentId);
  const [newPref, setNewPref] = useState('');
  const [msg, setMsg] = useState('');
  const [loaded, setLoaded] = useState(false);

  const flash = (msg: string) => {
    setMsg(msg);
    window.setTimeout(() => setMsg(''), 2500);
  };

  const loadThemes = () => {
    void memoryApi.themes
      .list()
      .then(setThemes)
      .catch(() => undefined);
  };
  const loadPrefs = () => {
    void memoryApi.preferences
      .list()
      .then(setPrefs)
      .catch(() => undefined);
  };

  const reload = () => {
    void memoryApi.persona
      .get()
      .then((p) => setPersona({ ...EMPTY_PERSONA, ...p }))
      .catch(() => undefined);
    loadThemes();
    loadPrefs();
    void memoryApi.stats()
      .then(setStats)
      .catch(() => undefined);
    void memoryApi.facts
      .view()
      .then(setFactsView)
      .catch(() => undefined);
  };

  useEffect(() => {
    reload();
    setLoaded(true);
 // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const savePersona = async () => {
    try {
      await memoryApi.persona.put(persona);
    } catch {
      flash(t('画像保存失败'));
    }
  };

  const addPref = async () => {
    const v = newPref.trim();
    if (!v) return;
    try {
      const r = await memoryApi.preferences.add('', v);
      if (!r.ok) {
        flash(r.error ?? t('添加失败'));
        return;
      }
      setNewPref('');
      loadPrefs();
    } catch {
      flash(t('偏好添加失败'));
    }
  };

  const delPref = async (key: string) => {
    try {
      await memoryApi.preferences.remove('', key);
      setPrefs((rows) => rows.filter((r) => r.key !== key));
    } catch {
      flash(t('删除失败'));
    }
  };

  const pinTheme = async (id: string | number) => {
    try {
      await memoryApi.themes.pin('', id);
      loadThemes();
    } catch {
      flash(t('操作失败'));
    }
  };

  const delTheme = async (id: string | number) => {
    try {
      await memoryApi.themes.remove(id);
      setThemes((rows) => rows.filter((r) => r.id !== id));
    } catch {
      flash(t('删除失败'));
    }
  };

  const decideProposal = async (id: string, approve: boolean) => {
    try {
      const ws = factsView?.workspace ?? '';
      if (approve) await memoryApi.facts.approve(id, ws);
      else await memoryApi.facts.reject(id, ws);
      flash(approve ? t('已批准：写入长期事实') : t('已拒绝提案'));
      reload();
    } catch (e) {
      flash(t('操作失败：{err}', { err: (e as Error).message }));
    }
  };

  const startRalph = async () => {
    const st = useSessionStore.getState();
    if (!st.currentId) {
      flash(t('先在左侧选一个会话'));
      return;
    }
    setStartingRalph(true);
    try {
      const r = await memoryApi.ralph(st.currentId);
      await st.fetchSessions();
      await st.selectSession(r.session_id);
      flash(t('已新建「续跑」会话并启动'));
    } catch (e) {
      flash(t('续跑失败：{err}', { err: (e as Error).message }));
    } finally {
      setStartingRalph(false);
    }
  };

  return (
    <>
      <section className="settings-sec">
        <div className="sec-title">{t('用户核心画像（L3 永恒记忆）')}</div>
        <label className="field">
          <span className="field-label">{t('🧭 身份（你是谁）')}</span>
          <input
            className="input"
            value={persona.identity}
            placeholder={t('如：开发者 / 音乐人……')}
            onChange={(e) => setPersona({ ...persona, identity: e.target.value })}
          />
        </label>
        <label className="field">
          <span className="field-label">{t('🎯 最深需求（为什么用 Agent）')}</span>
          <input
            className="input"
            value={persona.needs}
            placeholder={t('如：要能独立完成完整功能交付')}
            onChange={(e) => setPersona({ ...persona, needs: e.target.value })}
          />
        </label>
        <label className="field">
          <span className="field-label">{t('📏 核心原则（永远遵守的标准）')}</span>
          <input
            className="input"
            value={persona.principles}
            placeholder={t('如：改动前先拿测试基线；修复必须带验证')}
            onChange={(e) => setPersona({ ...persona, principles: e.target.value })}
          />
        </label>
        <div className="field-actions">
          <button className="btn ghost sm" onClick={() => void savePersona()}>{t('保存画像')}</button>
        </div>
        <p className="field-note">{t('全局唯一、每轮注入、永不过期——回答会始终贴合这里的内容。')}</p>
      </section>

      {stats?.cockpit && (
        <section className="settings-sec">
          <div className="sec-title">{t('记忆体检（Memory 分层）')}</div>
          <p className="field-note">
            {t('摘要卡 {cards} 张（阶段卡 {ch}）· 工作流 可用 {q} / 隔离 {qa} / 退休 {rt} / 晋升 {pr} · 命中 {hits}（成 {ok}/败 {fail}）', {
              cards: stats.cockpit.digests.cards,
              ch: stats.cockpit.digests.chapters,
              q: stats.cockpit.workflows.qualified,
              qa: stats.cockpit.workflows.quarantined,
              rt: stats.cockpit.workflows.retired,
              pr: stats.cockpit.workflows.promoted,
              hits: stats.cockpit.workflows.hits,
              ok: stats.cockpit.workflows.used_ok,
              fail: stats.cockpit.workflows.used_fail,
            })}
          </p>
          <p className="field-note">
            {t('工具记忆 {rows} 条用法 · 已固定 {p} 个 · 使用 {u} 次（成 {ok}/败 {fail}）· 离线整理 {n} 次（最近 {at}）', {
              rows: stats.cockpit.tools.rows,
              p: stats.cockpit.tools.promoted,
              u: stats.cockpit.tools.uses,
              ok: stats.cockpit.tools.used_ok,
              fail: stats.cockpit.tools.used_fail,
              n: stats.cockpit.consolidations.runs,
              at: stats.cockpit.consolidations.last_at || t('未跑'),
            })}
          </p>
          <p className="field-note">
            {t('近 30 次调用：平均 input {i} · cached {c}（缓存命中 {p}%）· 近 24h 改写省 {k} KB', {
              i: Math.round(stats.cockpit.usage.avg_input),
              c: Math.round(stats.cockpit.usage.avg_cached),
              p: stats.cockpit.usage.cache_hit_pct,
              k: Math.round(
                stats.cockpit.rewrites_24h.reduce((a, r) => a + r.saved_bytes, 0) / 1024,
              ),
            })}
          </p>
          <p className="field-note">
            {t('本地辅助：指令卡 {cards} · 硬规则 {r} · 代码符号 {code} · 类别 {cat} · 检索命中 {hits}/{lookups}（{rate}%）· 语义命中 {sem} · 归因 成{ok}/败{fail}/隔离{q} · bge-m3 {online}', {
              cards: stats.cockpit.engram.cards,
              r: stats.cockpit.engram.rules,
              code: stats.cockpit.engram.code_rows,
              cat: stats.cockpit.engram.categories ?? 0,
              hits: stats.cockpit.engram.stats?.hits ?? 0,
              lookups: stats.cockpit.engram.stats?.lookups ?? 0,
              rate: Math.round((stats.cockpit.engram.stats?.hit_rate ?? 0) * 100),
              sem: stats.cockpit.engram.stats?.semantic_hits ?? 0,
              ok: stats.cockpit.engram.feedback?.ok ?? 0,
              fail: stats.cockpit.engram.feedback?.fail ?? 0,
              q: stats.cockpit.engram.feedback?.quarantined ?? 0,
              online: stats.cockpit.engram.embed_online ? t('在线') : t('离线'),
            })}
          </p>
          {stats.cockpit.warmup && (
            <p className="field-note">
              {t('热缓存 {e}/{cap} 条 · 命中 {h}/{total}（{rate}%）· 预取 {pf} 次 / {pfms}ms · 读回 {rms}ms', {
                e: stats.cockpit.warmup.entries,
                cap: stats.cockpit.warmup.cap,
                h: stats.cockpit.warmup.warm_hits,
                total: stats.cockpit.warmup.warm_hits + stats.cockpit.warmup.disk_reads,
                rate: stats.cockpit.warmup.hit_rate,
                pf: stats.cockpit.warmup.prefetches,
                pfms: stats.cockpit.warmup.prefetch_ms,
                rms: stats.cockpit.warmup.read_ms,
              })}
            </p>
          )}
          {stats.cockpit.compiler && (
            <p className="field-note">
              {t('本地编译 {n} 轮：稳定前缀 {s} 字（{r}%）/ 动态 {d} 字 · 本地命中 {h} · 替代原文 {b} 字 · 拦截验证 {v} 次', {
                n: stats.cockpit.compiler.records,
                s: stats.cockpit.compiler.avg_stable_chars,
                r: stats.cockpit.compiler.avg_stable_ratio,
                d: stats.cockpit.compiler.avg_dynamic_chars,
                h: stats.cockpit.compiler.avg_local_hits,
                b: stats.cockpit.compiler.avg_replaced_bytes,
                v: stats.cockpit.compiler.avg_local_verified,
              })}
            </p>
          )}
          {stats.cockpit.adaptive && (
            <p className="field-note">
              {t('自适应装配 {state} · 分档：DAW/编码/调试 预算 {b1} 预取 {p1} · 界面/库/Shell {b2} · 代理 {b3} · 通用 {b4}', {
                state: stats.cockpit.adaptive.enabled ? t('开') : t('关'),
                b1: stats.cockpit.adaptive.tiers?.daw_coding_debug?.router_budget ?? 0,
                p1: stats.cockpit.adaptive.tiers?.daw_coding_debug?.prefetch_n ?? 0,
                b2: stats.cockpit.adaptive.tiers?.ui_database_shell?.router_budget ?? 0,
                b3: stats.cockpit.adaptive.tiers?.agent?.router_budget ?? 0,
                b4: stats.cockpit.adaptive.tiers?.general?.router_budget ?? 0,
              })}
            </p>
          )}
        </section>
      )}

      <section className="settings-sec">
        <div className="sec-title">{t('长期知识（一条事实一个文件 + 整理提案）')}</div>
        {factsView ? (
          <>
            <p className="field-note">
              {t('共 {n} 条事实（facts/ 一份一条）· 索引：{p}。批准提案才会写入/合并/退休事实。', {
                n: factsView.facts.length,
                p: factsView.index_path,
              })}
            </p>
            {factsView.proposals.length === 0 ? (
              <p className="field-note">
                {t('暂无待批准提案（离线整理发现跨会话复现的做法、或人工提交整理时，只出提案，批准才落盘）。')}
              </p>
            ) : (
              factsView.proposals.map((p) => (
                <div className="mem-row" key={p.id}>
                  <span className="mem-value" title={`${p.text}${p.reason ? ` · ${p.reason}` : ''}`}>
                    [{p.op}/{p.kind}] {p.text}
                  </span>
                  <button className="mem-act" title={t('批准')} onClick={() => void decideProposal(p.id, true)}>
                    <Icon name="check" size={13} />
                  </button>
                  <button className="mem-act" title={t('拒绝')} onClick={() => void decideProposal(p.id, false)}>
                    <Icon name="x" size={13} />
                  </button>
                </div>
              ))
            )}
          </>
        ) : (
          <p className="field-note">{t('加载中…')}</p>
        )}
      </section>

      <section className="settings-sec">
        <div className="sec-title">{t('续跑（新上下文）')}</div>
        <p className="field-note">
          {t('当前会话太长时：保留旧会话记录，新建同工作区「（续跑）」会话；交接消息指向 .real/cognition.md、longterm 索引与未决事项，立刻接着干（不重读旧对话）。')}
        </p>
        <button
          type="button"
          className="btn ghost sm"
          disabled={!currentId || startingRalph}
          onClick={() => void startRalph()}
        >
          {startingRalph ? t('启动中…') : t('用新上下文续跑当前会话')}
        </button>
      </section>

      <section className="settings-sec">
        <div className="sec-title">
          {t('主题加权')}{stats ? t('（共 {total} 条 · 永久 {perm} · 今日 {today}）', { total: stats.themes_total, perm: stats.themes_permanent, today: stats.freshness.today }) : ''}
        </div>
        {themes.length === 0 && <p className="field-note">{t('还没有主题——多轮深聊同一话题会自动提炼并累积重要度（架构/方向类话题自动标永久）。')}</p>}
        <div className="mem-table">
          {themes.map((th) => (
            <div className="mem-row" key={th.id}>
              <span className="mem-value" title={th.value}>{th.value}</span>
              <span className={`mem-pill${th.permanent ? ' perm' : ''}`}>{th.permanent ? t('永久') : t('重要度 {n}', { n: th.priority })}</span>
              {!th.permanent && (
                <button className="mem-act" title={t('标为永久重要（永不淘汰）')} onClick={() => void pinTheme(th.id)}>
                  <Icon name="target" size={13} />
                </button>
              )}
              <button className="mem-act" title={t('删除')} onClick={() => void delTheme(th.id)}>
                <Icon name="x" size={13} />
              </button>
            </div>
          ))}
        </div>
        <p className="field-note">{t('每轮对话自动提炼总提纲；同一话题反复深聊 → 重要度累积（≥90 定性永恒，永不淘汰）。')}</p>
      </section>

      <section className="settings-sec">
        <div className="sec-title">{t('偏好记忆')}{stats ? t('（{n} 条）', { n: stats.prefs_count }) : ''}</div>
        <div className="mem-table">
          {prefs.map((p) => (
            <div className="mem-row" key={p.key}>
              <span className="mem-value" title={p.value}>{p.value}</span>
              <button className="mem-act" title={t('删除')} onClick={() => void delPref(p.key)}>
                <Icon name="x" size={13} />
              </button>
            </div>
          ))}
        </div>
        <div className="field">
          <div className="field-actions">
            <input
              className="input"
              value={newPref}
              placeholder={t('手动添加偏好，如：回答不要用英文')}
              onChange={(e) => setNewPref(e.target.value)}
              onKeyDown={(e) => { if (e.nativeEvent.isComposing || e.keyCode === 229) return; if (e.key === 'Enter') void addPref(); }}
            />
            <button className="btn ghost sm" onClick={() => void addPref()} disabled={!newPref.trim()}>{t('添加')}</button>
          </div>
        </div>
        <p className="field-note">{t('对话里说"以后要…/不要…"也会自动记进来；跨会话生效，无需重申。')}</p>
      </section>

      {loaded && msg && <div className="save-msg">{msg}</div>}
    </>
  );
}
