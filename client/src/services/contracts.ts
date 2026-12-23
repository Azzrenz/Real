
export interface Session {
  id: string;
  title: string;
  status: SessionStatus;
  system_prompt: string;
  created_at: string;
  updated_at: string;
  /** Model chosen for this session; null or absent = follow the global default. */
  model?: string | null;
  /** Task area tag: the backend infers it from the round's changed paths, once, so it
   *  cannot drift. */
  area?: string | null;
  /** Bound agent id; empty = the default persona (byte-identical to pre-0021 behaviour). */
  agent_id?: string;
  /** Kanban column: todo | doing | done | blocked | archive. Separate from `status`,
   *  which is "is it running right now" — the two must never be conflated. */
  board?: string;
  /** 本会话的记忆共享覆盖（'shared' | 'session'）；absent = 跟随设置面板的全局默认 */
  memory_scope?: 'shared' | 'session' | string;
}

/** 房间成员（协作层 P2）。`agent_id` 是身份主键，`name` 是卡上的名字。 */
export interface Participant {
  agent_id: string;
  name: string;
  role: string;
  avatar: string;
  enabled: boolean;
}

/** ── 工作台层（P1）── */
export interface LedgerTotals {
  cost_yuan: number;
  calls: number;
  input_tokens: number;
  output_tokens: number;
  cached_tokens: number;
}

export interface BoardCard {
  id: string;
  title: string;
  area?: string | null;
  status: SessionStatus | string;
  agent_id: string;
  model?: string | null;
  updated_at: string;
}

export interface HistoryEntry {
  session_id: string;
  title?: string | null;
  seq: number;
  answer_digest: string;
  cost_yuan: number;
  agent_id: string;
  created_at: string;
}

export interface WorkspaceOverview {
  today: {
    tasks_touched: number;
    running: number;
    blocked: number;
    open: number;
    next_scheduled: { name: string; at: string } | null;
  };
  board: Record<string, BoardCard[]>;
  ledger: {
    today: LedgerTotals;
    week: LedgerTotals;
    by_agent: { agent_id: string; cost_yuan: number; turns: number }[];
  };
  history: HistoryEntry[];
  growth?: { pending: GrowthCandidate[]; recent_adopted: GrowthCandidate[] };
}

/** 一条候选经验：复盘产出、落盘待审。`status` 只会是 pending / adopted / rejected。 */
export interface GrowthCandidate {
  id: number;
  session_id: string;
  agent_id: string;
  /** skill=做法 / memory=结论 / rule=口径（写进卡的「我的口径」） */
  kind: 'skill' | 'memory' | 'rule' | string;
  name: string;
  category: string;
  summary: string;
  evidence: string;
  body: string;
  merge_into: string;
  status: 'pending' | 'adopted' | 'rejected' | string;
  created_at: string;
  decided_at: string;
  adopted_ref: string;
}

/** 上下文占比的一段（字节与占比都是实数，来自真正发出去的那一帧）。 */
export interface ContextSegment {
  key: 'shared_prefix' | 'tools' | 'history' | 'tool_output' | 'reasoning' | 'call_defs' | string;
  bytes: number;
  share: number;
}

export interface ContextUsage {
  latest: { at: string; total_bytes: number; segments: ContextSegment[] } | null;
  series: { at: string; total_bytes: number; segments: ContextSegment[] }[];
  usage: { input?: number | null; cached?: number | null; output?: number | null } | null;
  context_window: number | null;
  model: string | null;
}

export interface CardVersion {
  stamp: string;
  bytes: number;
  file: string;
}

/** 「像你几分」：已固化的成分，全是实数，不造总分。 */
export interface GrowthProfile {
  adopted: Record<string, number>;
  pending: number;
  rejected: number;
  agents: {
    id: string;
    name: string;
    enabled: boolean;
    rules: number;
    voice: number;
    card_chars: number;
  }[];
  memories: { agent: number };
  skills: { total: number; enabled: number };
  prefix: { bytes: number; total: number; share: number } | null;
}

/** One agent as listed by the backend. `card_stale` means AGENT.md was hand-edited after the
 *  index was written — the file wins, and the UI says so. */
export interface Agent {
  id: string;
  name: string;
  role: string;
  avatar: string;
  /** Empty = follow the global model setting. */
  model: string;
  enabled: boolean;
  card_stale: boolean;
  last_active_at: string;
  created_at: string;
}

export interface AgentCardParsed {
  name: string;
  role: string;
  avatar: string;
  model: string;
  skills: string[];
}

export interface AgentCardDoc {
  raw: string;
  card: AgentCardParsed | null;
  /** Human-readable parse error; non-null means the saved file does not parse. */
  error: string | null;
}

export type SessionStatus =
  | 'idle'
  | 'planning'
  | 'executing'
  | 'solving'
  | 'reflecting'
  | 'done'
  | 'error'
  | 'cancelled';

/** One option in an ask prompt. `detail` is required — an unexplained option is a guess. */
export interface ConfirmOption {
  label: string;
  detail: string;
  recommended: boolean;
}

export interface ConfirmRequestInfo {
  requestId: string;
  action: string;
  target: string;
  impact: string;
  riskLabel: string;
  workspaceCandidates?: string[];
  /** ask: the options; guard confirmations (delete / sensitive write / pick workspace) have none. */
  options?: ConfirmOption[];
}

export interface Message {
  id: string;
  session_id: string;
  role: 'user' | 'assistant' | 'tool' | 'reasoning';
  content: string;
  reasoning?: string;
  item_json: string | null;
  created_at: string;
}

export type ToolStatus = 'success' | 'error' | 'timeout';

export interface ContentPart {
  type: string;
  text?: string;
  uri?: string;
  mime_type?: string;
}

export interface ToolEnvelope {
  tool_call_id: string;
  name: string;
  status: ToolStatus;
  is_error: boolean;
  duration_ms: number;
  content: ContentPart[];
  truncated: boolean;
  meta?: Record<string, unknown>;
  exit_code?: number;
}

export interface ToolCall {
  id: string;
  session_id: string;
  plan_id: string | null;
  step_id: string | null;
  name: string;
  arguments: string;
  result_json: string | null;
  status: string;
  duration_ms: number;
  created_at: string;
}

export interface PlanStep {
  step_id: string; // #E1
  description: string;
  tool_name: string | null;
  tool_args: Record<string, unknown> | null;
  depends_on: string[];
  result?: string | null;
}

export interface Plan {
  plan_id: string;
  objective: string;
  steps: PlanStep[];
  status: string;
  created_at?: string;
}

export interface PlanRow {
  id: string;
  session_id: string;
  objective: string;
  steps_json: string;
  status: string;
  attempt: number;
  created_at: string;
}

export type SseEventKind =
  | 'room.turn'   // {agent_id, name, round, reason} —— 房间：这一棒轮到谁（在回答之前发）
  | 'room.stop'   // {rounds, budget, why, spent_today, daily_limit} —— 这一局收口
  | 'reasoning'
  | 'message'
  | 'tool'        // {tools:[{step_id,name,args,path,status,duration_ms,result_summary,reason,exit_code}]}
  | 'thinking'    // {status:'start'|'end', label, summary}
  | 'complete'    // {answer, tool_count, llm_calls, cost_yuan, peak_tag, cache_hit_ratio}
  | 'error'
  | 'cancelled'   // {message}
  | 'interrupted'
  | 'user_interjection'
  | 'llm.usage'   // {model,input,cached,output}
  // {items:[{type:'skill'|'memory',name,summary,evidence,category?,body?,merge_into?}], tool_calls}
  | 'evolution.candidates'
  | 'session.title'
  | 'confirm.request'   // {session_id,action,target,impact,risk_label,request_id}
  | 'confirm.cancelled' // {request_id}: the session was cancelled, nobody answered
  | 'confirm.resolved'  // {request_id, approved, trust_session}
  | 'progress'
  // {attempt,max,backoff_ms,reason,upstream} 上游繁忙·自动重试（瞬时态，后端只广播不落库）
  | 'llm.retry';

export interface SseEvent {
  seq: number;
  kind: SseEventKind;
  payload: Record<string, unknown>;
  ts?: string;
}

export interface LLMCall {
  label: string;
  input: number;
  cached: number;
  output: number;
  cost: number;
  peak: string;
  /** 费用分项（元）：未命中输入 / 缓存命中输入 / 输出 —— 让界面能回答“钱花在哪” */
  cost_miss?: number;
  cost_cached?: number;
  cost_output?: number;
}

export interface SessionDetail {
  session: Session;
  messages: Message[];
  tool_calls: ToolCall[];
  plans: PlanRow[];
  events?: SseEvent[];
  /** Whether older events exist; when false the "load earlier" entry is hidden. */
  events_has_earlier?: boolean;
}

/** Price tier of one model (RMB per million tokens); absent when the model has no price entry. */
export interface ModelPriceInfo {
  input_miss: number;
  input_cached: number;
  output: number;
  /** Flat pricing: the peak/off-peak multiplier does not apply. */
  flat?: boolean;
}

export interface ModelLabel {
  id: string;
  label: string;
  /** 一句话简介（悬停卡标题下那行灰字）；缺省 = 不显示 */
  desc?: string | null;
  /** 上下文窗口（token）；缺省/0 = 未知 */
  ctx?: number;
  /** 最大输出（token）；缺省/0 = 未知 */
  max_output?: number;
  /** 计价档位；缺省 = 未登记价格 */
  price?: ModelPriceInfo;
}

export interface ProviderInfo {
  id: string;
  name: string;
  base_url: string;
  /** 原生多模态（可看图） */
  vision?: boolean;
  /** 该厂商凭据可喂 web_search 工具 */
  web_search?: boolean;
  /** 思考参数怪癖：none / glm_always_on */
  thinking?: string;
  /** 上游协议：chat_completions / responses */
  protocol?: string;
  models: ModelLabel[];
}

/** 峰谷时段表：前后端同一套规则（北京时间、周末/节假日不计高峰）。 */
export interface PeakSchedule {
  enabled: boolean;
  multiplier: number;
  windows: Array<{ start: string; end: string }>;
  weekends_off: boolean;
  holidays: string[];
}

/** 此刻的峰谷状态（后端 pricing::is_peak_hour + current_multiplier）。 */
export interface PricingNow {
  peak: boolean;
  multiplier: number;
  schedule?: PeakSchedule;
}

/**
 * Tuning snapshot (backend `config::settings::TuningSnapshot`).
 * Effective values and factory defaults share one shape; the panel's "default X" reads from
 * `tuning_defaults` rather than hard-coding, so backend changes show up in the UI.
 */
export interface TuningSnapshot {
  max_rounds: number;
  compact_trigger: number;
  compact_keep_raw: number;
  compact_pressure_chars: number;
  task_keep_outputs: number;
  archive_keep_recent: number;
  max_output_tokens: number;
  task_stub_min_bytes: number;
  /** read 全文落盘线（字符，信封口径）。 */
  read_spill_threshold_chars: number;
  /** read 精读（mode=lines）落盘线（字符）。 */
  read_lines_spill_threshold_chars: number;
  /** 落盘预览保留头部（字符）。 */
  spill_preview_head_chars: number;
  /** 落盘预览保留尾部（字符）。 */
  spill_preview_tail_chars: number;
  /** spill 单文件字节硬上限。 */
  spill_max_file_bytes: number;
}

export interface EngramStatus {
  enabled: boolean;
  cards: number;
  rules: number;
  checklists: number;
  code_rows: number;
  semantic_loaded: boolean;
  semantic_cards: number;
  semantic_dim: number;
  embed_online: boolean;
  embed_url: string;
  semantic_enabled: boolean;
  per_turn_semantic: boolean;
  /** 经验卡类别数（多类别标签） */
  categories?: number;
  /** 卡片数最多的类别（top 16） */
  top_categories?: { name: string; cards: number }[];
  /** 经验卡结果归因：成功/失败/隔离数 */
  feedback?: { ok: number; fail: number; quarantined: number };
}

export interface Settings {
  llm_mode: 'mock' | 'real';
  model: string;
  model_label?: string;
  base_url: string;
  has_api_key: boolean;
  api_key_masked: string | null;
  has_glm_key?: boolean;
  default_system_prompt: string;
  thinking_mode: string;
  thinking_effort: string;
  model_efforts?: Record<string, string>;
  computer_use?: boolean;
  computer_use_mode?: 'background' | 'drive';
  /** Agent autonomy: strict / tools / freehand. */
  agent_mode?: string;
  /** realGuard reminder interval. */
  real_guard_interval?: string;
  /** 本地辅助·检索（Engram 静态知识表 / n-gram 查表）总开关 */
  aux_local?: boolean;
  /** 本地辅助·语义命中（bge-m3 语义向量）总开关 */
  aux_semantic?: boolean;
  /** 本地辅助状态快照（表规模 / 语义向量 / bge-m3 在线） */
  aux_status?: EngramStatus;
  /** Memory scope: shared = across sessions in one workspace; session = this task only. */
  memory_scope?: string;
  models: string[];
  model_labels?: ModelLabel[];
  providers?: ProviderInfo[];
  provider_has_key?: Record<string, boolean>;
  /** 此刻是否高峰价、乘几倍（一口价模型不吃倍率） */
  pricing_now?: PricingNow;
  max_rounds?: number;
  compact_trigger?: number;
  compact_keep_raw?: number;
  compact_pressure_chars?: number;
  task_keep_outputs?: number;
  archive_keep_recent?: number;
  max_output_tokens?: number;
  /** In-turn compaction threshold in bytes: tool output is compressed only above it. */
  task_stub_min_bytes?: number;
  /** read 全文落盘线（字符）—— 超过才把全文落盘、上下文只留预览。 */
  read_spill_threshold_chars?: number;
  /** read 精读落盘线（字符）—— mode=lines 用这条。 */
  read_lines_spill_threshold_chars?: number;
  /** 落盘预览保留头部（字符）。 */
  spill_preview_head_chars?: number;
  /** 落盘预览保留尾部（字符）。 */
  spill_preview_tail_chars?: number;
  /** spill 单文件字节硬上限。 */
  spill_max_file_bytes?: number;
  /** Factory default snapshot used for the panel's "default X"; backend is the source. */
  tuning_defaults?: TuningSnapshot;
  data_dir?: string | null;
  data_root_effective?: string;
  /** Factory default data root (D:\RealData on a machine with a D drive); null for remote clients. */
  data_dir_default?: string | null;
  /** Drive letters available for the data root, e.g. ["C:", "D:"]; null for remote clients. */
  data_drives?: string[] | null;
  server: { host: string; port: number };
}

export interface SettingsUpdate {
  llm_mode?: 'mock' | 'real';
  api_key?: string;
  base_url?: string;
  model?: string;
  /** When present the model is stored on that session; otherwise it changes the default. */
  session_id?: string;
  default_system_prompt?: string;
  thinking_mode?: string;
  thinking_effort?: string;
  model_effort?: { model: string; effort: string };
  computer_use?: boolean;
  computer_use_mode?: 'background' | 'drive';
  agent_mode?: string;
  real_guard_interval?: string;
  /** 本地辅助·检索（Engram 静态知识表）总开关 */
  aux_local?: boolean;
  /** 本地辅助·语义命中（bge-m3）开关 */
  aux_semantic?: boolean;
  /** Memory scope: shared (per workspace) or session (this task only). */
  memory_scope?: string;
  /**
   * Output language for model-produced content (thinking / narration / tool cards).
   * Mirrors the UI language switch (`useLang`); the backend reads it every turn.
   */
  output_lang?: 'zh' | 'en';
  max_rounds?: number;
  compact_trigger?: number;
  compact_keep_raw?: number;
  compact_pressure_chars?: number;
  task_keep_outputs?: number;
  archive_keep_recent?: number;
  /** Output token ceiling per call (a cap: exceeding it truncates). */
  max_output_tokens?: number;
  /** In-turn compaction threshold in bytes. */
  task_stub_min_bytes?: number;
  /** read 全文落盘线（字符）。 */
  read_spill_threshold_chars?: number;
  /** read 精读（mode=lines）落盘线（字符）。 */
  read_lines_spill_threshold_chars?: number;
  /** 落盘预览保留头部（字符）。 */
  spill_preview_head_chars?: number;
  /** 落盘预览保留尾部（字符）。 */
  spill_preview_tail_chars?: number;
  /** spill 单文件字节硬上限。 */
  spill_max_file_bytes?: number;
  data_dir?: string;
}

export interface TestResult {
  ok: boolean;
  url: string;
  status?: number;
  latency_ms?: number;
  note?: string;
  error?: string;
}

export interface Persona {
  identity: string;
  needs: string;
  principles: string;
}

export interface MemoryRow {
  id: string | number;
  value: string;
  priority: number;
  created_at: string;
  session_id?: string;
  permanent?: boolean;
}

export interface PreferenceRow {
  key: string;
  value: string;
  priority: number;
}

export interface MemoryCockpit {
  digests: { cards: number; sessions: number; chapters: number };
  workflows: {
    qualified: number;
    quarantined: number;
    retired: number;
    promoted: number;
    hits: number;
    used_ok: number;
    used_fail: number;
  };
  tools: { rows: number; promoted: number; uses: number; used_ok: number; used_fail: number };
  consolidations: { runs: number; last_at: string | null };
  usage: { avg_input: number; avg_cached: number; cache_hit_pct: number };
  rewrites_24h: Array<{ source: string; count: number; saved_bytes: number }>;
  engram: {
    enabled: boolean;
    cards: number;
    rules: number;
    checklists: number;
    code_rows: number;
    semantic_loaded: boolean;
    semantic_cards: number;
    embed_online: boolean;
    stats?: { lookups: number; hits: number; hit_rate: number; semantic_hits: number };
    categories?: number;
    top_categories?: { name: string; cards: number }[];
    feedback?: { ok: number; fail: number; quarantined: number };
  };
  warmup?: {
    enabled: boolean;
    entries: number;
    cap: number;
    top_n: number;
    warm_hits: number;
    disk_reads: number;
    hit_rate: number;
    prefetches: number;
    prefetch_ms: number;
    read_ms: number;
  };
  adaptive?: {
    enabled: boolean;
    tiers: Record<string, { scenario: string; router_budget: number; prefetch_n: number; eval_k: number; verifier: boolean }>;
  };
  compiler?: {
    records: number;
    avg_stable_chars: number;
    avg_dynamic_chars: number;
    avg_stable_ratio: number;
    avg_local_hits: number;
    avg_replaced_bytes: number;
    avg_local_verified: number;
  };
}

export interface LongtermFact {
  id: string;
  kind: string;
  summary: string;
  file: string;
}

export interface MemoryProposal {
  id: string;
  op: string;
  kind: string;
  text: string;
  target: string;
  reason: string;
  source: string;
  created_at: string;
}

export interface FactsView {
  workspace: string;
  index_path: string;
  facts: LongtermFact[];
  proposals: MemoryProposal[];
}

export interface RalphResetResult {
  ok: boolean;
  session_id: string;
  run_id: string;
  seed: string;
  note?: string;
}

export interface MemoryStats {
  themes_total: number;
  themes_permanent: number;
  themes_regular: number;
  prefs_count: number;
  freshness: { today: number; week: number; old: number };
  cockpit?: MemoryCockpit;
}

export interface ScheduledJob {
  id: string;
  name: string;
  prompt: string;
  cron_expr: string;
  natural_lang: string | null;
  workspace: string | null;
  enabled: boolean;
  last_run_at: string | null;
  last_status: 'running' | 'ok' | 'error' | null;
  last_result: string | null;
  next_run_at: string | null;
  created_at: string;
}

export interface ReadyResult {
  status: string;
  checks: {
    database: boolean;
    llm_mode: string;
    tools: string[];
  };
}

export type McpTransport = 'stdio' | 'http';

export interface McpServerConfig {
  name: string;
  transport: McpTransport;
  command?: string | null;
  args?: string[];
  url?: string | null;
  headers?: Record<string, string>;
}

export interface McpServerStatus {
  name: string;
  connected: boolean;
  tool_count: number;
  last_error?: string | null;
}

export interface McpListResult {
  servers: McpServerStatus[];
  saved: McpServerConfig[];
}

export interface McpApplyResult {
  ok: boolean;
  applied: string[];
  removed: string[];
  failed: Array<{ name: string; error: string }>;
  servers: McpServerStatus[];
}

