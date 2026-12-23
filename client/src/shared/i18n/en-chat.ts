/** Chat-facing English: the reply surface, the thinking rows, the right dock, and the skill dialog.
 *
 *  Same split reasoning as en-settings.ts and en-tools.ts. A few keys here are passed through a
 *  variable rather than written as t('...') at the call site -- the time formatters, the skill
 *  categories, the top-up provider names -- so they cannot be found by grepping for literals. */

export const enChat: Record<string, string> = {
  '复制为纯文本（去掉 Markdown 标记）': 'Copy as plain text (strip Markdown)',
  '复制为纯文本': 'Copy as plain text',
  '对话': 'Conversation',
  '发送消息': 'Send message',
  '换行（不发送）': 'New line (no send)',
  '截屏并加到附件': 'Screenshot to attachments',
  '模型 / 技能菜单里切换选项': 'Navigate model / skill menu',
  '大图查看': 'Image viewer',
  '上一张 / 下一张': 'Previous / next image',
  '关闭大图或弹层': 'Close viewer or popup',
  '通用': 'General',
  '打开本快捷键总览': 'Open this shortcut help',
  '关闭弹层 / 取消重命名': 'Close popup / cancel rename',
  '快捷键': 'Keyboard shortcuts',
  '点击预览': 'Click to preview',
  // ── Relative time (used by the dock's log list and the artifact groups) ───
  '刚刚': 'Just now',
  '{n} 分钟前': '{n} min ago',
  '{n} 小时前': '{n}h ago',
  '{n} 天前': '{n}d ago',
  '今天': 'Today',
  '昨天': 'Yesterday',
  '{m} 月 {d} 日': '{m}/{d}',

  // ── Durations and counts ─────────────────────────────────────────────────
  '{n} 行': '{n} lines',
  '{n} 字': '{n} chars',
  '{lines} 行 · {chars} 字': '{lines} lines · {chars} chars',
  '{n} 分钟': '{n} min',
  '{h} 时 {m} 分': '{h}h {m}m',
  '{m}分': '{m}m',
  '{m}分{r}秒': '{m}m{r}s',
  '还有 {blocks} 段 · {chars} 字未显示':
    '{blocks} more sections · {chars} chars hidden',
  '内容较长，已显示前 {n} 字符': 'Long content — showing the first {n} characters',
  '显示全部（{n} 字）': 'Show all ({n} chars)',
  '显示全部（{lines} 行 / {chars} 字符）': 'Show all ({lines} lines / {chars} chars)',
  '（约 {n} 字）': ' (~{n} chars)',
  '正在加载思考全文…{extra}': 'Loading the full reasoning…{extra}',

  // ── Cost line ────────────────────────────────────────────────────────────
  'API {n} 次': '{n} API calls',
  '输入 {i} · 输出 {o} · 输出花费 ¥{oc} · 未命中 {mi}': 'in {i} · out {o} · out cost ¥{oc} · miss {mi}',
  '花费构成：未命中 {a}% · 缓存 {b}% · 输出 {c}%': 'cost split: miss {a}% · cache {b}% · output {c}%',
  '缓存命中 {n}%': '{n}% cache hit',
  '共消耗 ¥{n}': 'spent ¥{n}',
  '高峰价 ×{n}': 'peak pricing ×{n}',
  '平峰价': 'off-peak pricing',
  '约 ¥{n}': '≈ ¥{n}',
  '已消耗 {tokens} tokens（{calls} 次 API 调用）':
    'Used {tokens} tokens ({calls} API calls)',
  '当前模型 {name}': 'Current model {name}',
  '本轮使用 {name}': 'This round used {name}',
  '本轮使用 {used} · 当前 {name}': 'This round used {used} · current {name}',

  // ── Reply surface ────────────────────────────────────────────────────────
  '↑ 更早记录（{n} 条）· 点击加载':
    '↑ {n} earlier messages · click to load',
  '✓ 已复制': '✓ Copied',
  '复制代码': 'Copy code',
  '没有可重新生成的消息': 'Nothing to regenerate',
  '任务运行中：文字插话才能入队（附件请等本轮结束再发）':
    'A task is running: only text can be queued (send attachments once this turn ends)',
  '插话已入队：下一轮边界生效，气泡将出现在插入点':
    'Interjection queued — it takes effect at the next turn boundary and appears at the insertion point',
  '1. 先看 hub.log 尾部 50 行…\n2. 探测 9560 /api/health…\n判完成：…':
    '1. tail the last 50 lines of hub.log…\n2. probe 9560 /api/health…\ndone when:…',

  // ── Attachments ──────────────────────────────────────────────────────────
  '{name} 读取失败': 'Could not read {name}',
  '{name} 超过 {mb}MB 上限': '{name} is over the {mb}MB limit',
  '最多只能带 {n} 个附件': 'At most {n} attachments',

  // ── Balance / top-up card ────────────────────────────────────────────────
  '账户余额不足': 'Account out of credit',
  '检测到该家欠费': 'This provider looks out of credit',
  '打开{name}充值页面': 'Open the {name} top-up page',
  'DeepSeek 开放平台': 'DeepSeek open platform',
  '智谱 GLM 开放平台': 'Zhipu GLM open platform',

  // ── Skill absorption card and the skill dialog ───────────────────────────
  '技能沉淀 · {n} 条': 'Skills to absorb · {n}',
  '预览': 'Preview',
  '写入后并入「{name}」技能': 'Will merge into the “{name}” skill',
  '写入后新建独立技能': 'Will create a new skill',
  '证据：{v}': 'Evidence: {v}',
  '每条独立写入；未点写入前不进技能库（防模型自评注水）':
    'Each one is written separately; nothing enters the skill library until you click write (guards against a model over-rating its own work)',
  '未分类': 'Uncategorised',
  // Category values are DATA -- they are stored and sent to the backend -- so the keys stay Chinese
  // and only the label shown to the user is translated.
  '架构': 'Architecture',
  '工程': 'Engineering',
  '排障': 'Troubleshooting',
  '应用': 'Applications',
  '技能名（字母/数字/中文/-/_）': 'Skill name (letters / digits / Chinese / - / _)',
  '分类（它属于哪一块，列表里显示在标题前）':
    'Category (which part it belongs to; shown before the title in the list)',
  '一句话说明（什么时候用它）': 'One-line description (when to use it)',
  '工作流正文（确定性步骤，模型照此执行）':
    'Workflow body (the deterministic steps the model follows)',
  '或直接输入工作区绝对路径，如 D:\\projects\\my-app':
    'Or type an absolute workspace path, e.g. D:\\projects\\my-app',

  // ── Settings store messages (surfaced above the save button) ─────────────
  '切换失败：{err}': 'Switch failed: {err}',
  '已切换到 {name}（即时生效）': 'Switched to {name} (takes effect immediately)',
  '清除失败：{err}': 'Clear failed: {err}',
  '删除失败': 'Delete failed',

  // ── Reply-tail artifact bar ──────────────────────────────────────────────
  '本轮产物': 'Artifacts',
  '在右侧预览': 'Open in right panel',
  '还有 {n} 个': '{n} more',
  '用时 {d}': 'in {d}',
  '花费 {c}': 'cost {c}',
  '{n} 次工具': '{n} tool calls',
  '这里还没有可交付产物': 'No deliverable artifacts yet',
  '结果范围': 'Result scope',
  '结果区': 'Results',
  '关闭结果区': 'Close results',
  '打开结果区': 'Open results',
  '本轮': 'This round',
  '本任务': 'Whole task',
  '已完成': 'Done',
  '进行中': 'Running',
  '失败': 'Failed',
  '已停止': 'Stopped',
  '网页产物': 'Web pages',
  '本轮没有生成网页': 'No web page was generated this round',
  '本轮改动': 'Changes this round',
  '本轮还没有写盘文件': 'No file was written this round',

  // ── Results panel: built-in browser ─────────────────────────────────────
  '网页页签': 'Web tabs',
  '新标签页': 'New tab',
  '后退': 'Back',
  '前进': 'Forward',
  '刷新': 'Reload',
  '本地路径或网址': 'Local path or URL',
  '打开': 'Open',
  '本轮网页': 'Web pages this round',
  '在上面输入地址，或从下面的本轮网页里挑一个。':
    'Enter an address above, or pick one of this round’s web pages below.',

  // ── Results panel ↔ composer ────────────────────────────────────────────
  '添加到对话': 'Add to chat',
  '已添加到对话输入框': 'Added to the chat input',

  // ── Long-running job badge ──────────────────────────────────────────────
  '长活已完成': 'Long job finished',
  '有长活在跑': 'A long job is running',

  // ── 项目进度卡（结果区「项目」页）────────────────────────────────────────
  '项目': 'Project',
  '项目进度': 'Project status',
  '现在到哪一步': 'Where it stands',
  '最近做完': 'Recently done',
  '最近做完（每轮自动记录）': 'Recently done (recorded automatically)',
  '接下来': 'Next up',
  '规矩与坑': 'Rules & traps',
  '一句话：现在处于哪个阶段': 'One line: which stage it is in now',
  '一行一件；最多四件': 'One per line; up to four',
  '一行一条：不能违反的约束 / 试过失败的做法':
    'One per line: constraints that must hold / approaches that failed',
  '这一轮跑完就会出现在这里': 'Appears here after a round finishes',
  '有改动未保存': 'Unsaved changes',
  '先选一个任务': 'Pick a task first',
  '保存中…': 'Saving…',
  '每次询问': 'Ask every time',
  '上下文': 'Context',
  '上下文用量': 'Context usage',
  '上下文 {p}%': 'Context {p}%',
  '上下文已满': 'Context full',
  '拖滑杆改「上下文涨到多少就压缩较早历史」：往左更早压、更省；往右保留更多历史、更占窗口。松手即保存。':
    'Drag to set when older history gets compacted: left = compact earlier (cheaper), right = keep more history (uses window). Saved on release.',

  '上下文 {p}%（已用 {u} / {w}）': 'Context {p}% used ({u} / {w})',
  '已使用': 'used',
  '系统提示与注入': 'System & injected',
  '对话消息': 'Conversation',
  '工具输出': 'Tool output',
  '思考内容': 'Reasoning',
  '估算值（按字符折算）；压缩触发线 {n}': 'Estimated from character counts; compaction trigger {n}',
  '读取中…': 'Loading…',
  '向前查看页签': 'Scroll tabs left',
  '向后查看页签': 'Scroll tabs right',
  '经验树（命中才注入）': 'Experience tree (injected only on match)',
  '项目总纲（常驻，每轮自动注入）': 'Project charter (always on, injected every turn)',
  '这个项目组该怎么干（流程 / 约定 / 踩过的坑）': 'How this project works (workflow / conventions / pitfalls)',
  '按小节写，一行一条：开发验证流程、契约、约定；保存后在该项目里每轮自动注入，不用调技能或读文件': 'One item per line or per section: build & verify steps, contracts, conventions. Saved here and injected every turn in this project — no skill call or file read needed.',
  '保存总纲': 'Save charter',
  '项目总纲已保存（之后在本项目里每轮自动注入）': 'Project charter saved (injected every turn in this project)',
  '常驻': 'Always on',
  '常驻：每轮直接注入，不靠触发词': 'Always on: injected every turn without trigger words',
  '设为常驻（每轮直接注入）': 'Pin (inject every turn)',
  '取消常驻': 'Unpin',
  '命中 {n} 次 · 有用 {u} · 没用 {b}': 'Hit {n} · useful {u} · useless {b}',
  '这条提醒有用': 'This reminder was useful',
  '这条提醒没用（之后不再注入）': 'This reminder was useless (stop injecting)',

  '还没有经验条目': 'No experience entries yet',
  '待确认的经验候选': 'Proposed experiences (awaiting confirmation)',
  '收进经验树': 'Add to tree',
  '经验内容（一句话）': 'Experience (one sentence)',
  '触发词，逗号分隔': 'Triggers, comma separated',
  '根节点': 'Root',
  '添加经验': 'Add experience',
  '手工添加': 'Added manually',
  '待办': 'Todos',
  '本次待办': 'Task todos',
  '这个任务还没有待办清单（多步任务时模型会建）': 'No todo list yet (the model creates one for multi-step tasks)',
  '思考强度': 'Thinking effort',
  '上下文窗口': 'Context window',
  '关': 'Off',
  '跟随全局': 'Follow global',
  '思考强度只对这一个模型生效（未设＝跟随设置里的全局档位）；上下文窗口由模型规格决定。':
    'Thinking effort applies to this model only (unset = follow the global setting); the context window comes from the model spec.',

  // ── Model menu: hover card ───────────────────────────────────────────────
  '这里只改这一个模型。没设过就跟随全局档位；设过之后，该模型每轮按你这档走。':
    'This one model only. Unset = follow the global level; once set, every round of this model runs at your level.',
  '价格': 'Price',
  '每百万 token（输入 / 输出）': 'per million tokens (input / output)',
  '最大输出': 'Max output',
  '峰谷价': 'Peak pricing',
  '一口价': 'Flat price',
  '高峰时段 {w}': 'Peak hours {w}',
  '支持看图': 'Vision',
  '支持联网搜索': 'Web search',
  '思考默认开启': 'Thinking on by default',
  '纯文本': 'Text only',
  '这个厂商还没有 API Key —— 点模型名会先让你粘贴一次':
    'This vendor has no API key yet — clicking the model asks for one first.',
  '需 Key': 'Key needed',
  '搜索模型…': 'Search models…',
  '没有匹配的模型': 'No matching model',
  '管理模型与凭据': 'Manage models & credentials',
  '电脑操作（截屏 / 鼠标 / 键盘）': 'Computer use (screenshot / mouse / keyboard)',
  '开启': 'On',
  '{n} 条可能过期：它引用的文件改过了':
    '{n} note(s) may be stale: files they reference have changed',
  '我看过了，按当前代码刷新': 'Reviewed — refresh against current code',
  '文件已不存在': 'File is gone',

  // ── Inline images / lightbox ────────────────────────────────────────────
  '点击放大': 'click to zoom',
  '查看大图：{name}': 'View larger: {name}',
  '还有 {n} 张': '{n} more image(s)',
  '还有 {n} 个网页': '{n} more page(s)',
  '上一张': 'Previous',
  '下一张': 'Next',
  '复制路径': 'Copy path',
  '已复制路径': 'Path copied',
  '图片': 'Image',
  '打开预览': 'Open preview',
  '在结果区预览：{path}': 'Open in the results panel: {path}',
  '在默认应用打开': 'Open in default app',
  '在外部浏览器打开': 'Open in external browser',
  '打开所在文件夹': 'Show in folder',
  '关闭页签': 'Close tab',
  '关闭其他页签': 'Close other tabs',
  '复制失败': 'Copy failed',
  // ── Voice input (mic button / Ctrl+D / 星星月亮 wake word) ──────────────
  '语音': 'Voice',
  '语音输入': 'Voice input',
  '停止语音': 'Stop voice',
  '停止语音（Ctrl+D）': 'Stop voice (Ctrl+D)',
  '语音输入（Ctrl+D）：说「星星月亮 + 要做的事」直接发送，不带口令只填入输入框':
    'Voice input (Ctrl+D): say “Xingxing Yueliang + task” to send, or just speak to fill the box',
  '聆听中…': 'Listening…',
  '识别中…': 'Transcribing…',
  '正在听…说「星星月亮 + 要做的事」直接发送；不带口令只填入输入框':
    'Listening… say “Xingxing Yueliang + task” to send, or just speak to fill the box',
  '正在识别这句话…': 'Transcribing…',
  '正在聆听… 点一下或 Ctrl+D 停止并识别': 'Listening… click or press Ctrl+D to stop and transcribe',
  '我在，说吧：「星星月亮 + 要做的事」': 'I am here — say “Xingxing Yueliang + task”',

  // ── Transport ────────────────────────────────────────────────────────────
  '请求超时（{s}s）——后端可能正在重启，请稍候，将自动重试':
    'Request timed out ({s}s) — the backend may be restarting; it will retry automatically',
  '操作模式': 'Operation mode',
  '后台语义（默认）': 'Background (default)',
  '接管鼠标键盘': 'Take over input',
  '后台语义：按窗口元素操作（不截屏、不挪鼠标、不抢焦点），适合前台由你操作、Real 在后台干活。接管模式才会放开截屏坐标点击与模拟键鼠。':
    'Background: act on window elements (no screenshots, no cursor moves, no focus stealing). Take-over mode enables coordinate clicks and simulated input.',
};
