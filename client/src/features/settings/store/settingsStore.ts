
import { create } from 'zustand';
import { persist } from 'zustand/middleware';
import { settingsApi } from '../../../services/domains/settings';
import type { Settings as BackendSettings, SettingsUpdate, TestResult, ModelLabel, ProviderInfo, TuningSnapshot } from '../../../services/contracts';
import { prettyModel } from '../../../shared/lib/format';
import { t } from '../../../shared/i18n';
import { useSessionStore } from '../../sessions/store/sessionStore';
import { useToastStore } from '../../../shared/store/toastStore';

export type RealTheme = 'dark' | 'light';

export const FALLBACK_MODELS = [
  'deepseek-flash',
  'glm-5.3-flash',
];

/** model id → human-readable version name (backend archive is the source of truth). */
function labelMap(list?: ModelLabel[]): Record<string, string> {
  return Object.fromEntries((list ?? []).map((m) => [m.id, m.label]));
}

interface SettingsState {
  theme: RealTheme;
  apiKey: string;
  baseUrl: string;
  model: string;
  mode: 'mock' | 'real';
  defaultSystemPrompt: string;
  thinkingMode: string;
  thinkingEffort: string;
  /** 按模型的思考强度覆盖（模型菜单里每个模型自己的那一档）：模型 id → low/high/max/none */
  modelEfforts: Record<string, string>;
  /** 本地辅助（Engram 静态知识表 / 经验检索）总开关 */
  auxLocal: boolean;
  /** 本地辅助·语义命中（bge-m3 语义向量）开关 */
  auxSemantic: boolean;
  /** 电脑操作（CUA）总开关 */
  computerUse: boolean;
  /** 电脑操作模式：background=后台语义默认（不碰鼠标）；drive=接管（坐标 + 模拟键鼠） */
  computerUseMode: 'background' | 'drive';
  /** 自主档：strict=现行 / tools=工具全开 / freehand=只给 run */
  agentMode: 'strict' | 'tools' | 'freehand';
  /** realGuard 提醒间隔 */
  realGuardInterval: 'off' | '6h' | '12h' | '24h' | '10rounds' | 'stage';
  /** Memory scope: shared = across sessions in one workspace; session = this task only. */
  memoryScope: string;
  sidebarCollapsed: boolean;
  autoApproveDanger: boolean;
  models: string[];
  /** model id → version name (backend model_labels; used wherever a human reads it). */
  modelLabels: Record<string, string>;
  /** Provider groups (backend providers); adding a provider means adding its JSON. */
  providers: ProviderInfo[];
  /** Provider id → whether a credential exists, which decides if we prompt for a key. */
  providerHasKey: Record<string, boolean>;
  glmReady: boolean;

  maxRounds: string;
  compactTrigger: string;
  compactKeepRaw: string;
  compactPressureChars: string;
  taskKeepOutputs: string;
  archiveKeepRecent: string;
  maxOutputTokens: string;
  taskStubMinBytes: string;
  readSpillThreshold: string;
  readLinesSpillThreshold: string;
  spillPreviewHead: string;
  spillPreviewTail: string;
  spillMaxFileBytes: string;
  /** Factory defaults from the backend; the panel's "default X" reads from here. */
  tuningDefaults: TuningSnapshot | null;
  /** Advanced parameters unlocked (local UI preference, persisted to localStorage). */
  advancedUnlocked: boolean;

  backend: BackendSettings | null;
  saving: boolean;
  savedMsg: string | null;
  testing: boolean;
  testResult: TestResult | null;

  setTheme: (t: RealTheme) => void;
  toggleTheme: () => void;
  toggleSidebar: () => void;
  toggleAutoApproveDanger: () => void;
  toggleAdvanced: () => void;
  patch: (p: Partial<Pick<SettingsState, 'apiKey' | 'baseUrl' | 'model' | 'defaultSystemPrompt' | 'thinkingMode' | 'thinkingEffort' | 'memoryScope' | 'maxRounds' | 'compactTrigger' | 'compactKeepRaw' | 'compactPressureChars' | 'taskKeepOutputs' | 'archiveKeepRecent' | 'maxOutputTokens' | 'taskStubMinBytes' | 'readSpillThreshold' | 'readLinesSpillThreshold' | 'spillPreviewHead' | 'spillPreviewTail' | 'spillMaxFileBytes'>>) => void;
  loadFromBackend: () => Promise<void>;
  saveToBackend: () => Promise<void>;
  clearApiKey: () => Promise<void>;
  testConnection: () => Promise<void>;
  /** Switch model: with a sessionId only that session changes, otherwise the global default. */
  switchModel: (model: string, apiKey?: string, sessionId?: string) => Promise<void>;
  /** 按模型保存思考强度覆盖；effort 传空串 = 清除（回落全局规则）。 */
  setModelEffort: (model: string, effort: string) => Promise<void>;
  /** 电脑操作总开关（写库，工具每次调用前读它）。 */
  setComputerUse: (on: boolean) => Promise<void>;
  setComputerUseMode: (m: 'background' | 'drive') => Promise<void>;
  setAgentMode: (m: 'strict' | 'tools' | 'freehand') => Promise<void>;
  setRealGuardInterval: (v: 'off' | '6h' | '12h' | '24h' | '10rounds' | 'stage') => Promise<void>;
  /** 本地辅助（辅助模型）总开关 */
  setAuxLocal: (on: boolean) => Promise<void>;
  /** 本地辅助·语义命中（bge-m3）开关 */
  setAuxSemantic: (on: boolean) => Promise<void>;
  /** 拉起 bge-m3 语义检索服务并刷新状态 */
  startEmbedding: () => Promise<void>;
}

function tuningPatch(s: SettingsState, u: SettingsUpdate) {
  // No backend snapshot yet: buffers may still hold local defaults, so sending them
  // would overwrite the server-side tuning values on an unrelated save.
  if (!s.backend) return;
  const map: Array<[keyof SettingsState, keyof SettingsUpdate]> = [
    ['maxRounds', 'max_rounds'],
    ['compactTrigger', 'compact_trigger'],
    ['compactKeepRaw', 'compact_keep_raw'],
    ['compactPressureChars', 'compact_pressure_chars'],
    ['taskKeepOutputs', 'task_keep_outputs'],
    ['archiveKeepRecent', 'archive_keep_recent'],
    ['maxOutputTokens', 'max_output_tokens'],
    ['taskStubMinBytes', 'task_stub_min_bytes'],
    ['readSpillThreshold', 'read_spill_threshold_chars'],
    ['readLinesSpillThreshold', 'read_lines_spill_threshold_chars'],
    ['spillPreviewHead', 'spill_preview_head_chars'],
    ['spillPreviewTail', 'spill_preview_tail_chars'],
    ['spillMaxFileBytes', 'spill_max_file_bytes'],
  ];
  for (const [buf, wire] of map) {
    const raw = String(s[buf] ?? '').trim();
    if (raw === '') continue;
    const n = Number(raw);
    if (Number.isFinite(n)) (u as Record<string, unknown>)[wire] = n;
  }
}

/**
 * Backend snapshot → input buffers.
 * A key the backend omits leaves the buffer empty (= leave that setting alone). Never invent
 * numbers here: hard-coded fallbacks drift from the backend constants and would write stale
 * values back to the server whenever the backend does not answer.
 */
function tuningBuffersFrom(b: BackendSettings): Pick<SettingsState, 'maxRounds' | 'compactTrigger' | 'compactKeepRaw' | 'compactPressureChars' | 'taskKeepOutputs' | 'archiveKeepRecent' | 'maxOutputTokens' | 'taskStubMinBytes' | 'readSpillThreshold' | 'readLinesSpillThreshold' | 'spillPreviewHead' | 'spillPreviewTail' | 'spillMaxFileBytes'> {
  const t = (v?: number) => (v == null ? '' : String(v));
  return {
    maxRounds: t(b.max_rounds),
    compactTrigger: t(b.compact_trigger),
    compactKeepRaw: t(b.compact_keep_raw),
    compactPressureChars: t(b.compact_pressure_chars),
    taskKeepOutputs: t(b.task_keep_outputs),
    archiveKeepRecent: t(b.archive_keep_recent),
    maxOutputTokens: t(b.max_output_tokens),
    taskStubMinBytes: t(b.task_stub_min_bytes),
    readSpillThreshold: t(b.read_spill_threshold_chars),
    readLinesSpillThreshold: t(b.read_lines_spill_threshold_chars),
    spillPreviewHead: t(b.spill_preview_head_chars),
    spillPreviewTail: t(b.spill_preview_tail_chars),
    spillMaxFileBytes: t(b.spill_max_file_bytes),
  };
}

export const useSettings = create<SettingsState>()(
  persist(
    (set, get) => ({
      theme: 'light',
      apiKey: '',
      baseUrl: 'https://api.deepseek.com',
      model: 'glm-5.3-flash',
      mode: 'mock',
      defaultSystemPrompt: '',
      thinkingMode: 'auto',
      // Must equal the backend default (REAL_THINKING_EFFORT=low in server/src/config.rs):
      // any divergence here writes the wrong value into the DB the moment settings are saved.
      thinkingEffort: 'low',
      modelEfforts: {},
      auxLocal: true,
      auxSemantic: true,
      computerUse: true,
      computerUseMode: 'background',
      agentMode: 'strict',
      realGuardInterval: '12h',
      memoryScope: 'shared',
      sidebarCollapsed: true,
      autoApproveDanger: false,
      models: FALLBACK_MODELS,
      modelLabels: {},
      providers: [],
      providerHasKey: {},
      glmReady: false,
      /**
        * Tuning input buffers: an empty string means "not fetched yet" or "leave unchanged".
         * The backend is the single source of truth for every number; never invent one here.
         */
      maxRounds: '',
      compactTrigger: '',
      compactKeepRaw: '',
      compactPressureChars: '',
      taskKeepOutputs: '',
      archiveKeepRecent: '',
      maxOutputTokens: '',
      taskStubMinBytes: '',
      readSpillThreshold: '',
      readLinesSpillThreshold: '',
      spillPreviewHead: '',
      spillPreviewTail: '',
      spillMaxFileBytes: '',
      tuningDefaults: null,
      advancedUnlocked: false,

      backend: null,
      saving: false,
      savedMsg: null,
      testing: false,
      testResult: null,

      setTheme: (theme) => set({ theme }),
      toggleTheme: () => set((s) => ({ theme: s.theme === 'dark' ? 'light' : 'dark' })),
      toggleSidebar: () => set((s) => ({ sidebarCollapsed: !s.sidebarCollapsed })),
      toggleAutoApproveDanger: () => set((s) => ({ autoApproveDanger: !s.autoApproveDanger })),
      toggleAdvanced: () => set((s) => ({ advancedUnlocked: !s.advancedUnlocked })),
      setAgentMode: async (m) => {
        set({ agentMode: m });
        try { await settingsApi.put({ agent_mode: m }); } catch { /* 下一轮 load 会纠正 */ }
      },
      setRealGuardInterval: async (v) => {
        set({ realGuardInterval: v });
        try { await settingsApi.put({ real_guard_interval: v }); } catch { /* 同上 */ }
      },
      setAuxLocal: async (on) => {
        set({ auxLocal: on });
        try {
          const s = await settingsApi.put({ aux_local: on });
          set({ backend: s, auxLocal: s.aux_local !== false });
        } catch (e) {
          set({ auxLocal: !on });
          useToastStore.getState().show(t('保存失败：{err}', { err: (e as Error).message }), 'error');
        }
      },
      setAuxSemantic: async (on) => {
        set({ auxSemantic: on });
        try {
          const s = await settingsApi.put({ aux_semantic: on });
          set({ backend: s, auxSemantic: s.aux_semantic !== false });
        } catch (e) {
          set({ auxSemantic: !on });
          useToastStore.getState().show(t('保存失败：{err}', { err: (e as Error).message }), 'error');
        }
      },
      startEmbedding: async () => {
        try {
          await settingsApi.startEmbedding();
          await get().loadFromBackend();
        } catch (e) {
          useToastStore.getState().show(t('启动失败：{err}', { err: (e as Error).message }), 'error');
        }
      },
      patch: (p) => set(p),

      loadFromBackend: async () => {
        try {
          const s = await settingsApi.get();
          set({
            backend: s,
            mode: s.llm_mode,
            model: s.model,
            baseUrl: s.base_url,
            models: s.models || [],
            modelLabels: labelMap(s.model_labels),
            providers: s.providers || [],
            providerHasKey: (s.provider_has_key || {}) as Record<string, boolean>,
            modelEfforts: s.model_efforts || {},
            auxLocal: s.aux_local !== false,
            auxSemantic: s.aux_semantic !== false,
            computerUse: s.computer_use !== false,
            computerUseMode: s.computer_use_mode === 'drive' ? 'drive' : 'background',
            agentMode: (s.agent_mode as 'strict' | 'tools' | 'freehand') || 'strict',
            realGuardInterval: (s.real_guard_interval as 'off' | '6h' | '12h' | '24h' | '10rounds' | 'stage') || '12h',
            glmReady: !!s.has_glm_key,
            defaultSystemPrompt: s.default_system_prompt,
            thinkingMode: s.thinking_mode || 'auto',
            thinkingEffort: s.thinking_effort || 'low',
            memoryScope: s.memory_scope || 'shared',
            tuningDefaults: s.tuning_defaults ?? null,
            ...tuningBuffersFrom(s),
          });
        } catch (e) {
          console.warn('[settings] 后端设置拉取失败（后端未启动？）', e);
          set({ backend: null, models: FALLBACK_MODELS, modelLabels: {}, providers: [], providerHasKey: {} });
        }
      },

      saveToBackend: async () => {
        const { apiKey, baseUrl, model, defaultSystemPrompt, thinkingMode, thinkingEffort, memoryScope, agentMode, realGuardInterval } = get();
        // Carry the current session along: the backend writes both the session row and the global
        // default. The composer's model chip reads the session level while this panel reads the
        // global one, so both layers have to be written for the two to stay in step.
        const payload: SettingsUpdate = {
          base_url: baseUrl,
          model,
          default_system_prompt: defaultSystemPrompt,
          thinking_mode: thinkingMode,
          thinking_effort: thinkingEffort,
          memory_scope: memoryScope,
          agent_mode: agentMode,
          real_guard_interval: realGuardInterval,
          ...(apiKey.trim() ? { api_key: apiKey.trim() } : {}),
        };
        tuningPatch(get(), payload);
        set({ saving: true, savedMsg: null });
        try {
          const s = await settingsApi.put(payload);
          set({
            backend: s,
            apiKey: '',
            mode: s.llm_mode,
            model: s.model,
            baseUrl: s.base_url,
            models: s.models || [],
            modelLabels: labelMap(s.model_labels),
            providers: s.providers || [],
            providerHasKey: (s.provider_has_key || {}) as Record<string, boolean>,
            defaultSystemPrompt: s.default_system_prompt,
            thinkingMode: s.thinking_mode || 'auto',
            thinkingEffort: s.thinking_effort || 'low',
            modelEfforts: s.model_efforts || {},
            auxLocal: s.aux_local !== false,
            auxSemantic: s.aux_semantic !== false,
            computerUse: s.computer_use !== false,
            computerUseMode: s.computer_use_mode === 'drive' ? 'drive' : 'background',
            agentMode: (s.agent_mode as 'strict' | 'tools' | 'freehand') || 'strict',
            realGuardInterval: (s.real_guard_interval as 'off' | '6h' | '12h' | '24h' | '10rounds' | 'stage') || '12h',
            memoryScope: s.memory_scope || 'shared',
            tuningDefaults: s.tuning_defaults ?? null,
            ...tuningBuffersFrom(s),
            savedMsg: t('已保存，即时生效（无需重启）'),
          });
        } catch (e) {
          set({ savedMsg: t('保存失败：{err}', { err: (e as Error).message }) });
        } finally {
          set({ saving: false });
        }
      },

      clearApiKey: async () => {
        set({ saving: true });
        try {
          const s = await settingsApi.clearApiKey();
          set({ backend: s, apiKey: '', mode: s.llm_mode, savedMsg: t('API Key 已清除，已切回 Mock 模式') });
        } catch (e) {
          set({ savedMsg: t('清除失败：{err}', { err: (e as Error).message }) });
        } finally {
          set({ saving: false });
        }
      },

      testConnection: async () => {
        set({ testing: true, testResult: null });
        try {
          const r = await settingsApi.test();
          set({ testResult: r });
        } catch (e) {
          set({ testResult: { ok: false, url: get().baseUrl, error: (e as Error).message } });
        } finally {
          set({ testing: false });
        }
      },

      switchModel: async (model, apiKey, sessionId) => {
        set({ saving: true, savedMsg: null });
        try {
          const payload: SettingsUpdate = {
            model,
            ...(apiKey && apiKey.trim() ? { api_key: apiKey.trim() } : {}),
            ...(sessionId ? { session_id: sessionId } : {}),
          };
          const s = await settingsApi.put(payload);
          // C 方案：带 session_id 的切换**只改这个任务**，全局默认原地不动。所以回写时
          // 不能拿响应里的 model（那是默认值）当会话模型 —— 用用户点的那一个。
          if (sessionId) useSessionStore.getState().setSessionModel(sessionId, model);
          set({
            backend: s,
            apiKey: '',
            mode: s.llm_mode,
            model: s.model,
            baseUrl: s.base_url,
            models: s.models || [],
            modelLabels: labelMap(s.model_labels),
            providers: s.providers || [],
            providerHasKey: (s.provider_has_key || {}) as Record<string, boolean>,
            modelEfforts: s.model_efforts || {},
            auxLocal: s.aux_local !== false,
            auxSemantic: s.aux_semantic !== false,
            computerUse: s.computer_use !== false,
            computerUseMode: s.computer_use_mode === 'drive' ? 'drive' : 'background',
            agentMode: (s.agent_mode as 'strict' | 'tools' | 'freehand') || 'strict',
            realGuardInterval: (s.real_guard_interval as 'off' | '6h' | '12h' | '24h' | '10rounds' | 'stage') || '12h',
            glmReady: !!s.has_glm_key,
            savedMsg: t('已切换到 {name}（即时生效）', {
              name: prettyModel(sessionId ? model : s.model, labelMap(s.model_labels)),
            }),
          });
        } catch (e) {
          set({ savedMsg: t('切换失败：{err}', { err: (e as Error).message }) });
          throw e;
        } finally {
          set({ saving: false });
        }
      },
      setModelEffort: async (model, effort) => {
        try {
          const s = await settingsApi.put({ model_effort: { model, effort } });
          set({ backend: s, modelEfforts: s.model_efforts || {} });
        } catch (e) {
          useToastStore.getState().show(t('保存失败：{err}', { err: (e as Error).message }), 'error');
          throw e;
        }
      },

      setComputerUse: async (on) => {
        try {
          const s = await settingsApi.put({ computer_use: on });
          set({ backend: s, computerUse: s.computer_use !== false });
        } catch (e) {
          useToastStore.getState().show(t('保存失败：{err}', { err: (e as Error).message }), 'error');
          throw e;
        }
      },

      setComputerUseMode: async (m) => {
        try {
          const s = await settingsApi.put({ computer_use_mode: m });
          set({
            backend: s,
            computerUseMode: s.computer_use_mode === 'drive' ? 'drive' : 'background',
          });
        } catch (e) {
          useToastStore.getState().show(t('保存失败：{err}', { err: (e as Error).message }), 'error');
          throw e;
        }
      },
    }),
    {
      name: 'real-settings-v2',
      partialize: (s) =>
        ({
          theme: s.theme,
          autoApproveDanger: s.autoApproveDanger,
          advancedUnlocked: s.advancedUnlocked,
        } as SettingsState),
      // The sidebar always starts collapsed: panel width is a fixed part of the
      // default layout, so a stale "expanded" from the last run must not win.
      merge: (persisted, current) => ({
        ...current,
        ...(persisted as Partial<SettingsState>),
        sidebarCollapsed: true,
      }),
    },
  ),
);

/**
 * 三处模型展示（设置面板 / 输入框 chip / 回答顶部）共用的唯一口径：
 * 当前任务选过模型就用它，否则回落全局默认。改这一处，三处一起变。
 */
export function useEffectiveModel(): {
  model: string;
  globalModel: string;
  sessionModel: string | null;
  scoped: boolean;
} {
  const globalModel = useSettings((s) => s.model);
  const sessionModel = useSessionStore((s) =>
    s.currentId ? (s.sessions.find((x) => x.id === s.currentId)?.model ?? null) : null,
  );
  return {
    model: sessionModel || globalModel,
    globalModel,
    sessionModel,
    scoped: !!sessionModel,
  };
}
