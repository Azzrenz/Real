// English for the workspace (P1) and agent-identity (P0) surfaces.
//
// Split out for the same reason as en-settings.ts / en-chat.ts: the main dictionary hit its
// length limit and is edited department by department. Keys are the exact Chinese source text.

export const enWorkspace: Record<string, string> = {
  // ── 视图切换 ──
  任务: 'Tasks',
  工作台: 'Workspace',

  // ── 工作台 · 头部 ──
  '件未收口': 'open',
  '下次自动执行': 'Next scheduled',
  刷新: 'Refresh',
  '刷新中…': 'Refreshing…',
  '读取账本…': 'Reading the ledger…',
  '读取失败：{msg}': 'Could not load: {msg}',

  // ── 工作台 · 名册墙 ──
  选一个自己: 'Pick a self',
  '点一张卡，就用它开一个任务': 'Click a card to start a task as that one',
  '{n} 件在手': '{n} open',
  空闲: 'Idle',
  '给它一个名字和一句职责': 'Give it a name and a one-line role',
  '还没有 Agent。点右边那张卡建一个。': 'No agents yet. Use the card on the right to create one.',

  // ── 工作台 · 今日 ──
  '动过的任务': 'Tasks touched',
  '在跑': 'Running',
  '卡住': 'Blocked',
  '有任务正在跑，切回「任务」页可以看实时流。':
    'A task is running — switch back to Tasks to watch the live stream.',
  '当前没有在跑的任务。': 'Nothing is running right now.',

  // ── 工作台 · 账本 ──
  账本: 'Ledger',
  本周: 'This week',
  '输入 token': 'Input tokens',
  '缓存命中': 'Cache hits',
  '调用次数': 'Calls',

  // ── 工作台 · 看板 ──
  看板: 'Board',
  待办: 'To do',
  在做: 'Doing',
  完成: 'Done',
  '拖到别的栏，或点开它': 'Drag to another column, or click to open',

  // ── 工作台 · 历史 ──
  运行历史: 'Run history',
  '还没有跑完的回合。': 'No completed turns yet.',
  '已删除的任务': 'Deleted task',

  // ── Agent 身份条 ──
  '这个任务由谁执行': 'Who runs this task',
  '下一个任务由谁执行': 'Who runs the next task',
  默认人格: 'Default persona',
  当前任务: 'This task',
  下一个任务: 'Next task',
  '不挂身份，用全局系统提示': 'No identity — use the global prompt',
  '没写职责': 'No role set',
  '卡被手改过，以文件为准': 'Card was edited by hand; the file wins',
  已手改: '· edited by hand',
  '新建 Agent': 'New agent',
  '改这张卡': 'Edit card',

  // ── 房间（P2）──
  '拉进当前任务（多人接活）': 'Pull into the current task (multiple hands)',
  拉人失败: 'Could not add that agent',
  '+{n}': '+{n}',
  房间: 'Room',

  // ── Agent 卡编辑窗 ──
  '读取中…': 'Reading…',
  '这段就是 AGENT.md 原文。frontmatter 之后必须有 <!-- #card -->，正文 800 字以内。':
    'This is the raw AGENT.md. After the frontmatter there must be a <!-- #card --> marker, and the body stays under 800 characters.',
  名字: 'Name',
  'id（可选，目录名）': 'id (optional, used as the folder name)',
  '职责（一句话）': 'Role (one line)',
  '人格正文（可留空，建完再改）': 'Card body (can be empty; edit it later)',
  '你只管一件事……遇到什么活该拒绝，说清楚。':
    'You do one thing only… and say clearly which work you refuse.',
  '中文名派生不出合法 id（会变成空），所以中文名请显式填一个英文 id。':
    'A Chinese name cannot be turned into a valid id, so give it an English id explicitly.',
  '保存中…': 'Saving…',
  阿罗: 'Aluo',
  管资料整理与归档: 'Keeps files organised and archived',
};
