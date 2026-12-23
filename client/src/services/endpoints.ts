
function ws(workspace: string): string {
  return `?workspace=${encodeURIComponent(workspace)}`;
}

export const EP = {
  health: () => '/health',
  ready: () => '/ready',

  sessions: {
    list: () => '/api/sessions',
    create: () => '/api/sessions',
    detail: (id: string, withEvents = false) =>
      `/api/sessions/${id}?skeleton=true&events=${withEvents ? 1 : 0}`,
    patch: (id: string) => `/api/sessions/${id}`,
    board: (id: string) => `/api/sessions/${id}/board`,
    participants: (id: string) => `/api/sessions/${id}/participants`,
    participant: (id: string, agentId: string) =>
      `/api/sessions/${id}/participants/${encodeURIComponent(agentId)}`,
    remove: (id: string) => `/api/sessions/${id}`,
    thinking: (id: string, from: number, to: number) =>
      `/api/sessions/${id}/thinking?from=${from}&to=${to}`,
    events: (id: string, before: number) =>
      `/api/sessions/${id}/events/before?before=${before}`,
  },

  chat: {
    send: (id: string) => `/api/sessions/${id}/chat`,
    interject: (id: string) => `/api/sessions/${id}/interject`,
    cancel: (id: string) => `/api/sessions/${id}/cancel`,
    confirm: (id: string) => `/api/sessions/${id}/confirm`,
    ralph: (id: string) => `/api/sessions/${id}/ralph`,
  },

  events: {
    stream: (id: string, after: number) => `/api/sessions/${id}/events?after=${after}`,
    poll: (id: string, after: number) => `/api/sessions/${id}/events?after=${after}&poll=true`,
  },

  /** Reveal a path in the OS file manager (clicking a filename on a tool card). */
  reveal: () => '/api/reveal',

  auth: {
    /** 换设备 token（唯一未鉴权入口；配对页直接对绝对地址发，不走这里的 http 封装）。 */
    pair: () => '/api/auth/pair',
    /** 已配对设备列表：既用来列设备，也当「我的 token 还有效吗」的探针。 */
    devices: () => '/api/auth/devices',
    /** 换一次性 SSE 票据：EventSource 不能自定义 header，非回环来源只能靠 `?ticket=`。 */
    sseTicket: () => '/api/auth/sse-ticket',
  },

  settings: {
    get: () => '/api/settings',
    put: () => '/api/settings',
    test: () => '/api/settings/test',
    startEmbedding: () => '/api/settings/embedding/start',
  },

  memory: {
    persona: () => '/api/memory/persona',
    preferences: (workspace = '') => `/api/memory/preferences${ws(workspace)}`,
    addPreference: () => '/api/memory/preferences',
    removePreference: (workspace: string, key: string) =>
      `/api/memory/preferences?workspace=${encodeURIComponent(workspace)}&key=${encodeURIComponent(key)}`,
    themes: (workspace = '') => `/api/memory/themes${ws(workspace)}`,
    pinTheme: () => '/api/memory/themes/pin',
    removeTheme: (id: string | number) => `/api/memory/themes/${encodeURIComponent(String(id))}`,
    digests: (workspace = '') => `/api/memory/digests${ws(workspace)}`,
    stats: (workspace = '') => `/api/memory/stats${ws(workspace)}`,
    proposals: (workspace = '') => `/api/memory/proposals${ws(workspace)}`,
    approveProposal: (id: string) => `/api/memory/proposals/${encodeURIComponent(id)}/approve`,
    rejectProposal: (id: string) => `/api/memory/proposals/${encodeURIComponent(id)}/reject`,
  },

  /** 项目进度卡（交接班）：按会话取工作区，不接受前端指定路径。 */
  cognition: {
    get: (sessionId: string) => `/api/cognition?session_id=${encodeURIComponent(sessionId)}`,
    put: () => '/api/cognition',
    rebase: () => '/api/cognition/rebase',
  },

  /** 项目总纲（属于项目组的常驻流程/约定）：每轮在该项目里自动注入。 */
  projectRules: {
    get: (sessionId: string) => `/api/project-rules?session_id=${encodeURIComponent(sessionId)}`,
    put: () => '/api/project-rules',
  },

  mcp: {
    list: () => '/api/mcp/servers',
    save: () => '/api/mcp/servers',
    apply: () => '/api/mcp/servers/apply',
  },

  /** Agent 身份层（0021）：卡是真相源，enabled 只是运行开关。 */
  agents: {
    list: () => '/api/agents',
    create: () => '/api/agents',
    remove: (id: string) => `/api/agents/${encodeURIComponent(id)}`,
    card: (id: string) => `/api/agents/${encodeURIComponent(id)}/card`,
    enabled: (id: string) => `/api/agents/${encodeURIComponent(id)}/enabled`,
    history: (id: string) => `/api/agents/${encodeURIComponent(id)}/history`,
    historyItem: (id: string, stamp: string) =>
      `/api/agents/${encodeURIComponent(id)}/history/${encodeURIComponent(stamp)}`,
  },

  /** 工作台层（P1）：一次聚合（今日 / 看板 / 账本 / 历史）+ 看板拖拽。 */
  workspace: {
    overview: () => '/api/workspace/overview',
  },

  /** 养成层（P4）：候选经验（人点头才落库）+ 上下文占比（真实帧统计）。 */
  growth: {
    pending: () => '/api/evolution/pending',
    session: (id: string) => `/api/sessions/${id}/evolution`,
    adopt: (id: number) => `/api/evolution/${id}/adopt`,
    reject: (id: number) => `/api/evolution/${id}/reject`,
    contextUsage: (id: string) => `/api/sessions/${id}/context-usage`,
    profile: () => '/api/growth/profile',
  },

  schedule: {
    list: () => '/api/schedules',
    create: () => '/api/schedules',
    remove: (id: string) => `/api/schedules/${id}`,
    toggle: (id: string) => `/api/schedules/${id}/toggle`,
    run: (id: string) => `/api/schedules/${id}/run`,
  },
} as const;
