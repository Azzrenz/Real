// English strings, keyed by the exact Chinese source text.

import { enSettings } from './en-settings';
import { enTools } from './en-tools';
import { enChat } from './en-chat';
import { enMobile } from './en-mobile';
import { enWorkspace } from './en-workspace';
import { enSkills } from './en-skills';
import { enGrowth } from './en-growth';

export const en: Record<string, string> = {
  // ── Shell / title bar ────────────────────────────────────────────────
  设置: 'Settings',
  打开设置: 'Open settings',
  编辑: 'Edit',
  帮助: 'Help',
  撤销: 'Undo',
  重做: 'Redo',
  剪切: 'Cut',
  复制: 'Copy',
  粘贴: 'Paste',
  '关于 Real Agent…': 'About Real Agent…',
  返回项目入口: 'Back to project entry',
  切换视图: 'Switch view',
  最小化: 'Minimize',
  最大化: 'Maximize',
  '关闭（缩到系统托盘）': 'Close (to tray)',
  关闭: 'Close',
  '关于 Real Agent': 'About Real Agent',
  'Real Agent 工作台': 'Real Agent Workspace',
  '本地优先的 AI 执行伙伴。你下指令，它想清楚再动手：深度思考过程、每一步工具执行与旁白都透明摊在面板上——没有黑箱，跑完还能回头逐行看它为什么这么做、卡在哪、花了多少钱。':
    'A local-first AI execution partner. You give the order, it thinks before acting: the reasoning, every tool call and its narration sit in the open. No black box — afterwards you can go back line by line and see why it did what it did, where it got stuck, and what it cost.',
  它擅长: 'Good at',
  '本地项目操作：改代码、跑命令、查日志': 'Local project work: edit code, run commands, read logs',
  联网检索与网页读取: 'Web search and page reading',
  '过程全透明：思考 / 工具 / 旁白 / 账单': 'Fully transparent: thinking / tools / narration / cost',
  '取消与失败也不赖账：已耗 token 与金额可见': 'Cancellations and failures still accounted: spent tokens and cost stay visible',
  技术构成: 'Built with',
  '壳：Tauri 2（自绘标题栏 / 托盘常驻）': 'Shell: Tauri 2 (custom title bar, tray-resident)',
  '界面：React + TypeScript': 'UI: React + TypeScript',
  '编排：Rust 后端（收敛循环 + 工具执行）': 'Orchestration: Rust backend (convergence loop, tool execution)',
  '模型：DeepSeek / 智谱 GLM（BigModel）': 'Models: DeepSeek / Zhipu GLM (BigModel)',
  '本地数据优先 · 会话与事件存于本机数据库': 'Local-first — sessions and events live in your own database',

  // ── Sidebar / session list ───────────────────────────────────────────
  新建任务: 'New task',
  新任务: 'New task',
  重命名: 'Rename',
  删除任务: 'Delete task',
  '点击上方「新建任务」开始': 'Click “New task” above to start',
  切换到浅色: 'Switch to light',
  切换到深色: 'Switch to dark',
  展开侧栏: 'Expand sidebar',
  收起侧栏: 'Collapse sidebar',
  开关侧栏: 'Toggle sidebar',
  刚刚: 'just now',
  '{n} 分钟前': '{n} min ago',
  '{n} 小时前': '{n} h ago',
  '{n} 天前': '{n} d ago',
  今天: 'Today',
  昨天: 'Yesterday',
  更早: 'Earlier',

  // ── Chat header dock ─────────────────────────────────────────────────
  任务列表: 'Task list',
  历史提问: 'Question history',
  还没有提问: 'No questions yet',
  '（提问）': '(question)',
  筛选任务: 'Filter tasks',
  搜索任务: 'Search tasks',
  搜任务标题: 'Search task titles',
  '上下键选择 · 回车直达': 'Up/Down to pick · Enter to open',
  还没有任务: 'No tasks yet',
  没有匹配的任务: 'No matching tasks',

  // ── App shell ────────────────────────────────────────────────────────
  '火种点燃中…': 'Igniting…',
  星火可以燎原: 'A single spark can start a prairie fire',
  开始: 'Start',
  '描述任务或随便聊聊…（回车开始，Shift + 回车换行）': 'Describe a task or just talk… (Enter to start, Shift + Enter for a new line)',

  // ── Start page guide ─────────────────────────────────────────────────
  左侧的任务: 'Tasks live on the left',
  '鼠标移到窗口最左边，点露出的箭头拉出侧栏；展开后每一条就是一个任务。':
    'Move the pointer to the far left edge and click the arrow that appears — every row in the panel is one task.',
  切换与回溯: 'Switch and rewind',
  '标题栏正中两个入口：左边「任务列表」换任务，右边「历史提问」回到这个任务里问过的任何一句。':
    'Two entries in the middle of the title bar: “Task list” on the left switches tasks, “Question history” on the right jumps back to anything you asked in this one.',
  设置与外观: 'Settings and appearance',
  '左上角 Real Agent 打开设置——主题、语言、模型都在里面。':
    'Real Agent in the top-left opens settings, where theme, language and models live.',
  它能干什么: 'What it can do',
  '读你的项目、跑命令、查日志，也能联网检索；顶上「工作台」能看见谁在干活、钱花在哪，还能给它加技能。':
    'Reads your project, runs commands, checks logs, searches the web. The Workspace tab shows who is working, what it costs, and lets you add skills.',

  // ── Composer ─────────────────────────────────────────────────────────
  '一键到底': 'Jump to latest',
  '拖动调整输入区高度': 'Drag to resize the input area',
  '松手即添加附件（最多 {n} 个）': 'Release to attach (up to {n})',
  '已挂技能：{name}': 'Skill attached: {name}',
  '移除技能': 'Remove skill',
  '移除技能 {name}': 'Remove skill {name}',
  '本轮按这 {n} 个技能执行': 'This round runs {n} skills',
  '本轮按此技能执行': 'This round runs this skill',
  '移除附件': 'Remove attachment',
  '移除附件 {name}': 'Remove attachment {name}',
  '任务运行中——输入文字按 Enter 插话（入队，下一轮自动生效）':
    'Task running — type and press Enter to interject (queued, takes effect next round)',
  '描述任务或随便聊聊…（可拖入/粘贴文件作为附件）':
    'Describe a task or just talk… (drop or paste files to attach)',
  '粘贴文本_{n}字.txt': 'pasted-text_{n}chars.txt',
  '技能：点一条直接调用': 'Skills: click one to invoke it directly',
  '技能列表': 'Skill list',
  '技能': 'Skills',
  '危险操作自动放行中：删除/注册表/敏感写入不再弹窗，直接批准。点此恢复逐次确认':
    'Dangerous operations are auto-approved: deletes, registry and sensitive writes go through without asking. Click to confirm each one again.',
  '危险操作逐次确认中：每次删除/注册表/敏感写入都会弹窗问你。点此改为自动放行':
    'Dangerous operations ask every time: each delete, registry or sensitive write prompts you. Click to auto-approve them instead.',
  '自动放行': 'Auto-approve',
  '确认弹窗': 'Ask each time',
  '发送插话（入队，下一轮生效）': 'Send interjection (queued, effective next round)',
  '停止当前任务': 'Stop the current task',
  '发送': 'Send',
  '发送插话': 'Send interjection',
  '停止': 'Stop',
  '发送中': 'Sending',

  // ── Skill picker ─────────────────────────────────────────────────────
  '（无说明）': '(no description)',
  '打开详情窗口失败': 'Could not open the detail window',
  '已重命名为「{name}」': 'Renamed to “{name}”',
  '已打开：{path}': 'Opened: {path}',
  '搜索技能': 'Search skills',
  '新技能名': 'New skill name',
  '保存': 'Save',
  '删除确认': 'Delete confirmation',
  '删除「{name}」？': 'Delete “{name}”?',
  '删除技能 {name}': 'Delete skill {name}',
  '删除（需确认）': 'Delete (asks first)',
  '加载中…': 'Loading…',
  '没有匹配「{q}」的技能': 'No skill matches “{q}”',
  '暂无技能': 'No skills yet',
  '管理技能…': 'Manage skills…',
  '{n} 个技能': '{n} skills',
  '{n} 步': '{n} steps',
  '已固定 · 点击取消': 'Pinned · click to unpin',
  '点击固定': 'Click to pin',
  '独立窗口': 'Separate window',
  '技能操作': 'Skill actions',
  '打开文件夹': 'Open folder',
  '取消置顶': 'Unpin',
  '置顶到最前': 'Pin to top',
  '重命名…': 'Rename…',
  '删除技能…': 'Delete skill…',
  '切换主题': 'Switch theme',
  '删除': 'Delete',
  '取消': 'Cancel',

  // ── Confirm modal ────────────────────────────────────────────────────
  '高风险': 'High risk',
  '需确认': 'Needs confirmation',
  '提示': 'Note',
  'Agent 正在等待你的决定，未响应时它不会继续。':
    'The agent is waiting on your decision — it will not continue until you answer.',
  '需要你定一下': 'Your call is needed',
  '选择工作区': 'Choose a workspace',
  '危险操作确认': 'Confirm a dangerous operation',
  '决策': 'Decision',
  '工作区': 'Workspace',
  '选择一个工作区继续': 'Choose a workspace to continue',
  '当前无效路径': 'Current invalid path',
  '对象': 'Target',
  '候选项': 'Options',
  '推荐': 'Suggested',
  '点一个选项看它的代价，或者在下面直接写你想怎么做。':
    'Pick an option to see what it costs, or just write what you want below.',
  '我想怎么做': 'What I want to do',
  '不选也行。写清你的想法，它就按你写的走。':
    'Optional. Describe what you want and it will follow that instead.',
  '或直接输入工作区绝对路径，如 D:\\projects\\my-app':
    'Or type an absolute workspace path, e.g. D:\\projects\\my-app',
  '关闭会话即失效，最安全': 'Expires when the session closes — safest',
  '影响全部任务，可在设置里清除': 'Affects every task; clearable in settings',
  '会一直等你——不做选择，任务就停在这一步。':
    'It waits indefinitely — until you choose, the task stays on this step.',
  '会一直等你——不答复，任务就停在这一步。':
    'It waits indefinitely — until you answer, the task stays on this step.',
  '先不做（Esc）': 'Not now (Esc)',
  '先选一项，或写下你想怎么做': 'Pick an option, or write what you want to do',
  '就按这个走': 'Go with this',
  '拒绝（Esc）': 'Reject (Esc)',
  '写入会话工作区并用它重跑命令': 'Set as the session workspace and rerun with it',
  '先选择或输入一个路径': 'Choose or type a path first',
  '以此路径继续': 'Continue with this path',
  '拒绝': 'Reject',
  '允许（记住）': 'Allow (remember)',
  '允许本次': 'Allow once',
  '本会话内': 'In this session',
  '同类操作不再询问': "the same operations won't ask again",
  '之后': 'From then on',
  '所有会话同类操作都不再询问': 'no session will ask again',

  // ── Settings panel: tabs, model, credentials ─────────────────────────
  '外观': 'Appearance',
  '颜色主题': 'Colour theme',
  '模型与凭据': 'Model & credentials',
  '对话行为': 'Conversation',
  '记忆与上下文': 'Memory & context',
  '调优': 'Tuning',
  '定时任务': 'Scheduled tasks',
  '按点自动跑任务': 'Run tasks on a schedule',
  'MCP 服务器': 'MCP servers',
  '接入外部工具服务': 'Connect external tool services',
  '关于': 'About',
  '服务状态': 'Service status',
  '关于 Real': 'About Real',
  '恢复默认': 'Restore defaults',
  'Mock 演示模式（未配置 API Key）': 'Mock demo mode (no API key configured)',
  '后端未连接（请先启动服务）': 'Backend not connected (start the service first)',
  '已配置（留空则不改动）': 'Configured (leave blank to keep as is)',
  '粘贴智谱 Key（open.bigmodel.cn 获取）': 'Paste the Zhipu key (from open.bigmodel.cn)',
  '测试中…': 'Testing…',
  '测试连接': 'Test connection',
  '再点一次确认清除': 'Click again to confirm removal',
  '清除 API Key': 'Remove API key',
  '保存中…': 'Saving…',
  '保存设置': 'Save settings',
  '保存数据目录': 'Save data directory',
  '留空即使用内置规则（server/prompts/workflow/system.md）':
    'Leave blank to use the built-in rules (server/prompts/workflow/system.md)',
  '输入框左下角的模型芯片可一键互切 DeepSeek / GLM（后端按档案联动换端点与 Key）。':
    'The model chip at the bottom-left switches DeepSeek / GLM in one click (the backend swaps endpoint and key together).',
  '思考内容按输出单价计费（官方定价页），是输出成本的主要来源。DeepSeek 关闭即真关思考（reasoning.effort=none）；GLM-5.3-flash 官方不支持关闭思考（thinking.type 仅 enabled），关闭模式对 GLM 取最低档 low。':
    'Reasoning is billed at the output rate and is the main driver of output cost. For DeepSeek, off means truly off (reasoning.effort=none); GLM-5.3-flash has no off switch (thinking.type only accepts enabled), so “off” falls back to the lowest setting, low.',
  '每轮对话自动提炼主题（重要度加权，架构/方向类自动永久）、记录偏好与凭证（token 给过一次不再问）。':
    'Each round distils a topic (importance-weighted; architecture and direction topics become permanent) and records preferences and credentials (a token is asked for once).',
  '以下可直接管理——钉永久 / 删除 / 手动补充。':
    'Manage them directly below — pin permanently, delete, or add manually.',
  '所有模型与调优设置保存后即时生效（无需重启），持久化在本机 SQLite。API Key 只存本机后端，界面永远只显示掩码。':
    'Model and tuning settings apply immediately after saving (no restart) and persist in the local SQLite. API keys live only in the local backend; the UI always shows a mask.',
  '安装目录只放程序本体；运行产生的数据统一写数据根。留空用默认位置；改后需重启——启动时自动把旧数据迁入新目录。环境变量 REAL_DATA_DIR 优先级更高。':
    'The install directory holds only the program; all runtime data goes to the data root. Blank uses the default; changing it needs a restart — old data is migrated into the new directory at startup. The REAL_DATA_DIR environment variable takes precedence.',
  '这几类操作被 Agent 触发时会先弹窗。这里给每类定一个默认做法（对所有会话生效）；某个会话里勾过「不再询问」的会记在该会话上，见下方。':
    'These operations prompt when the agent triggers them. Set a default per category here (applies to every session); choosing “don’t ask again” inside a session is remembered on that session — see below.',
  '清除本会话全部': 'Clear all for this session',
  '全部恢复为「每次询问」': 'Reset all to “ask every time”',
  '每次询问': 'Ask every time',
  '自动允许': 'Auto-allow',
  '自动拒绝': 'Auto-reject',
  '按任务复杂度自动：简单问答关思考（快而省），复杂任务开思考':
    'By task complexity: simple questions skip reasoning (faster, cheaper), complex tasks reason',
  '始终开启思考': 'Always reason',
  '始终关闭思考（最快最省）': 'Never reason (fastest, cheapest)',
  '自适应': 'Adaptive',
  '始终开启': 'Always on',
  '关闭思考': 'Off',
  '所有规划都深度思考（更准但更慢更贵）。': 'Every plan reasons deeply (more accurate, slower and costlier).',
  '所有规划都不思考（最快最省，复杂任务质量可能下降）。':
    'No plan reasons (fastest and cheapest; quality may drop on complex tasks).',
  '低': 'Low',
  '高': 'High',
  '最大': 'Max',
  '最大轮次': 'Max rounds',
  '上下文 token 预算': 'Context token budget',
  '单次输出 token 上限': 'Max output tokens per call',
  '一个回合（你说一句 → 模型做完）最多跑几轮。到顶由系统终止并按未完成归档。调大 = 允许它多试几轮，更慢也更贵；调小 = 更早放弃。范围 1–200。':
    'How many rounds one turn (you speak once → the model finishes) may run. Hitting the cap ends it and files it as unfinished. Higher = more retries, slower and costlier; lower = gives up sooner. Range 1–200.',
  '每一次调用模型时发出去的那一份输入，体积安全线。算的是：系统提示、记忆、工具定义、对话历史、工具结果加起来。这一个值同时定两条线：① 超过它就强制压缩历史腾地方；② 归档启动线 = 本值的 33%（设 30000 就是 9900，几乎每轮都撞上）。调小 = 压缩频繁、缓存反复作废、模型记不清前面做过什么；调大 = 触发少、历史稳，但每次调用的输入基数大。最小 10000。':
    'The size ceiling for one request payload: system prompt, memory, tool definitions, history and tool results combined. This single value sets two lines: (1) above it, history is compacted to make room; (2) the archive trigger = 33% of it (30000 → 9900, hit on nearly every round). Lower = frequent compaction, caches invalidated repeatedly, the model loses track of what it did; higher = fewer triggers and steadier history, at the cost of a larger input base per call. Minimum 10000.',
  '一次请求里模型最多写多少 token。它是天花板，不是控制回复长短的旋钮：正常答复碰不到，超了会被当场切断，切到的是长代码和长参数。输出的单价是整份请求里最贵的一段（约命中部分的 200 倍），所以这一项收小是真的省钱；但也别小到切掉长参数。实际请求还会被所选模型的上限再压一次，取两者较小。范围 1024–1000000。':
    'How many tokens the model may write per request. It is a ceiling, not a length knob: normal answers never reach it, but exceeding it cuts the reply mid-way — and what gets cut is long code and long arguments. Output is the most expensive segment of a request (about 200× the cached part), so lowering this genuinely saves money; just do not clip long arguments. The selected model’s own limit applies as well, whichever is lower. Range 1024–1000000.',
  '同一个回合里，最近这几条工具输出永远保留原文，只有更早的才可能被压。给少 = 更早的输出被压、缓存作废（贵约 20 倍）；给多 = 少动历史，模型也能回看自己刚做过什么，代价是输入略长。范围 1–50。':
    'Within a turn, the most recent tool outputs always keep their full text; only older ones may be compressed. Lower = older outputs get compressed and the cache is invalidated (about 20× costlier); higher = history is left alone and the model can look back at what it just did, at the cost of a slightly longer input. Range 1–50.',
  '早先的工具输出超过多少字节才被压成开头 300 字。压一次就作废一次缓存（贵约 20 倍），所以调小看着省 token，净账通常是亏的；调大 = 少动历史。压掉不是删除，全文仍留在暂存目录，但模型必须重跑一次工具才看得到。实测 2642 条工具输出：设 4608 压掉两成、设 8192 压掉一成二、设 800 压掉六成八（把编辑要用的行号和原文依据一起压没）。范围 128–4000000；想几乎不压就填上限。':
    'How many bytes an older tool output must exceed before it is compressed to its first 300 characters. Each compression invalidates the cache once (about 20× costlier), so lowering it looks like a token saving but usually nets a loss; raising it leaves history alone. Compressed is not deleted — the full text stays in the spill directory, but the model must rerun the tool to see it. Measured over 2642 tool outputs: 4608 compresses 20%, 8192 compresses 12%, 800 compresses 68% (taking the line numbers and source the next edit needs with it). Range 128–4000000; use the ceiling to compress almost nothing.',
  '跨回合时，最近这几个回合保留全文，更早的整段换成一行摘要。给少 = 更早的回合被换掉，那一刻缓存作废（贵约 20 倍）；给多 = 少动历史。实际保留数会取本值与窗口内回合数的较小值，设得比窗口还大也用不满。范围 2–200。':
    'Across turns, the most recent few keep their full text while older ones collapse into a one-line summary. Lower = older turns get replaced the moment the cache dies (about 20× costlier); higher = history is left alone. The effective number is the smaller of this value and the rounds in the window, so setting it above the window changes nothing. Range 2–200.',
  '整段正文累计超过它才启动归档。启动归档 = 把更早的回合正文换成摘要 = 缓存作废一次（贵约 20 倍），所以它必须大于窗口正常装满的量，否则每轮都归档、每轮都赔。最小 1000。':
    'Archive starts only once the accumulated body exceeds this. Archiving = replacing older turn bodies with summaries = one cache invalidation (about 20× costlier), so it must exceed what the window normally holds — otherwise every round archives and every round pays. Minimum 1000.',
  '跨会话记忆攒到这么多条才开始考虑压缩。它只是条件之一，还要同时满足下面的压力阈值。最小 2。':
    'Compaction is considered only after cross-session memory reaches this many entries. It is one condition of two — the pressure threshold below must also be met. Minimum 2.',
  '压缩时最近这几条原文保留不动，更早的才压成摘要。调大 = 记得更久，代价是记忆区更长。最小 1。':
    'When compacting, the most recent entries keep their full text; only older ones become summaries. Higher = longer memory, at the cost of a bigger memory block. Minimum 1.',
  '记忆累计字符数低于它就不压缩。与上面的条数条件必须同时满足才动手。单位是字符，一个汉字算一个。最小 1000。':
    'Below this accumulated character count, no compaction happens. Both this and the entry-count condition above must hold. Counted in characters, one CJK character counting as one. Minimum 1000.',
  '下面的值决定模型能看多远、记多久。调错不会报错，只有两种后果：上下文暴涨，':
    'These values decide how far back the model can see and how long it remembers. A wrong setting never raises an error; it has only two outcomes: context balloons, or',
  '或者历史被反复改写——后者更贵，每改一次，紧接的那一次调用就按全价重算。':
    'history is rewritten over and over — the costlier one, because each rewrite makes the very next call pay full price.',
  '所以默认锁住只读。鼠标悬停在参数名上会显示它是干什么的。数值由后端校验，越界会被拒绝并给出原因。':
    'That is why it is locked read-only by default. Hover a parameter name to see what it does. The backend validates every value and rejects out-of-range input with a reason.',
  '天花板，不是回复长短的旋钮：正常答复碰不到，超了会被切断，切到的是长代码与长参数。':
    'A ceiling, not a length knob: normal answers never reach it, but exceeding it cuts the reply — and what gets cut is long code and long arguments.',
  '实际还会被所选模型的上限再压一次，取两者较小。':
    'The selected model’s own limit applies as well, whichever is lower.',
  '管更早的几步还看不看得见。以下每一项动手时都会改写历史——历史一变，':
    'These govern whether earlier steps stay visible. Every item below rewrites history when it acts — and once history changes,',
  '服务商缓存的前缀就整段作废，紧接的那一次调用按全价重算，实测贵约 20 倍':
    'the provider’s cached prefix is voided entirely, making the very next call pay full price — measured at roughly 20×.',
  '回合内保留最近工具输出条数': 'Tool outputs kept verbatim within a turn',
  '回合内工具输出压缩线': 'Compression threshold for tool outputs in a turn',
  '单位字节。早先的工具输出超过这个数才被压成开头 300 字。压一次就作废一次缓存，净账通常亏；':
    'In bytes. An older tool output is compressed to its first 300 characters only above this. Each compression invalidates the cache, which usually nets a loss;',
  '正文保留最近回合数': 'Recent turns kept verbatim',
  '正文归档启动线': 'Archive trigger for the body',
  '整段正文累计超过这个字节数才启动上面的归档。启动一次就作废一次缓存；':
    'Archiving starts only once the accumulated body exceeds this many bytes. Each start invalidates the cache;',
  '跨会话记忆攒到一定程度才会压。两个条件同时满足才动手——条数超过触发值，且累计字符超过压力阈值。':
    'Cross-session memory compacts only past a threshold. Both conditions must hold: entries above the trigger, and accumulated characters above the pressure threshold.',
  '触发条数': 'Trigger entry count',
  '保留原文条数': 'Entries kept verbatim',
  '压力阈值': 'Pressure threshold',
  '保存后即时生效，无需重启；值写入本机 SQLite，下次启动时覆盖环境变量的初值。留空表示不改动该项。':
    'Applies immediately after saving, no restart needed; values persist in the local SQLite and override the environment defaults on next start. Blank leaves the item unchanged.',
  '默认': 'Default',
  '出厂默认：输出上限 8192、回合上限 20、保留最少，落盘线 8,000 字符。单次最便宜、调用次数最少；代价是模型记性短，长任务可能中途迷路。':
    'Factory default: 8192 output tokens, 20 rounds and minimal retention — read results spill at the 8000-character line. Cheapest per call and fewest calls; the trade-off is a short memory — long tasks may lose their way.',
  '平衡': 'Balanced',
  '已停用（灰度）：回合 50、输出上限 65536、落盘线 16,000。':
    'Disabled (greyed out): 50 rounds and 65536 output tokens — read results spill at the 16000-character line.',
  '点「默认」一键套用并立即保存。': 'Click "Default" to apply and save it right away.',
  '以下参数已固定为出厂值，仅供查看，不再开放修改。鼠标悬停在参数名上可看到它是干什么的。':
    'These parameters are fixed at their factory values and are read-only now. Hover a name to see what it does.',
  '「默认」= 8,000 线（出厂值，上下文最省）；16,000 线那一档已停用。':
    '"Default" = an 8000-character line (the factory value, most frugal with context); the 16000-character preset is disabled.',

  // ── MCP ──────────────────────────────────────────────────────────────
  '移除': 'Remove',
  '移除这条配置': 'Remove this entry',

  // ── Migration batch: app shell, tools, auto-naming ───────────────────
  '聊天输入 /技能名 即按它执行。': 'Type /skill-name in the chat to run that skill.',
  '立即运行（新建一个会话）': 'Run now (starts a new session)',
  '创建任务': 'Create task',
  '创建中…': 'Creating…',
  '正在准备…': 'Preparing…',
  '正在恢复会话…': 'Restoring the session…',
  '任务失败': 'Task failed',
  '任务被取消': 'Task cancelled',
  '任务已被取消': 'Task cancelled',
  '已完成': 'Done',
  '完成但有异常': 'Finished with warnings',
  '进行中': 'In progress',
  '失败': 'Failed',
  '未知错误': 'Unknown error',
  '上次成功': 'Last success',
  '上次失败': 'Last failure',
  '应用重启，任务被中断': 'The app restarted and the task was interrupted',
  '任务已停止，这条插话未被执行': 'The task stopped; this interjection never ran',
  '界面渲染出错': 'The interface failed to render',
  '加载失败，点击标题重试': 'Load failed — click the title to retry',
  '重试': 'Retry',
  '刷新状态': 'Refresh status',
  '加载更早记录': 'Load earlier records',
  '展开': 'Expand',
  '收起': 'Collapse',
  '展开思考': 'Expand reasoning',
  '收起思考': 'Collapse reasoning',
  '展开代码块': 'Expand code block',
  '收起代码块': 'Collapse code block',
  '展开执行过程': 'Expand the run',
  '收起执行过程': 'Collapse the run',
  '查看错误详情': 'Show error details',
  '收起错误详情': 'Hide error details',
  '复制代码': 'Copy code',
  '复制思考全文': 'Copy the full reasoning',
  '已复制': 'Copied',
  '已复制思考全文': 'Full reasoning copied',
  '深度思考': 'Deep reasoning',
  '正在推理中': 'Reasoning',
  '推理已完成': 'Reasoning complete',
  '（该阶段未输出思考原文）': '(this stage produced no reasoning text)',
  '执行中 · 输出在跑完后回填': 'Running · output is filled in once it finishes',
  'LLM 调用': 'LLM calls',
  '赞': 'Helpful',
  '已赞': 'Marked as helpful',
  '不满意': 'Not helpful',
  '已标记不满意': 'Marked as not helpful',

  // ── Migration batch: skills, MCP, memory, schedule ───────────────────
  '添加技能': 'Add skill',
  '添加服务器': 'Add server',
  '保存技能': 'Save skill',
  '保存配置': 'Save config',
  '保存失败': 'Save failed',
  '写入中…': 'Writing…',
  '写入技能库': 'Write to the skill library',
  '已写入技能库 ✓': 'Written to the skill library ✓',
  '已并入技能 ✓': 'Merged into the skill ✓',
  '已安装技能': 'Installed skills',
  '技能内容加载失败': 'Could not load the skill content',
  '切换模型': 'Switch model',
  '切换失败': 'Switch failed',
  '确认并切换': 'Confirm and switch',
  '粘贴 API Key': 'Paste the API key',
  '厂商控制台': 'the vendor console',
  '应用': 'Apply',
  '应用中…': 'Applying…',
  '应用到运行时': 'Apply to runtime',
  '名称，如 filesystem': 'Name, e.g. filesystem',
  '有服务器还没填名称': 'A server is still missing its name',
  '接入外部工具服务（MCP 协议：本地命令或 HTTP 地址）。保存只写入配置，点「应用到运行时」才真正连上——连接失败的原因会显示在对应服务器下面。':
    'Connect external tool services (MCP: a local command or an HTTP address). Saving writes the config only; click "Apply to runtime" to actually connect — a failure reason shows under that server.',
  '0 9 * * * 或 每天早上 9 点': '0 9 * * * — or "every day at 9am"',
  '删除技能': 'Delete skill',
  '已启用': 'Enabled',
  '已停用': 'Disabled',
  '点击启用': 'Click to enable',
  '点击停用': 'Click to disable',
  '已取消': 'Cancelled',
  '编辑（载入输入框）': 'Edit (loads into the input)',
  '记忆': 'Memory',
  '标为永久重要（永不淘汰）': 'Mark as permanently important (never pruned)',
  '添加失败': 'Could not add',
  '手动添加偏好，如：回答不要用英文': 'Add a preference by hand, e.g. "answer in Chinese"',
  '如：开发者 / 音乐人……': 'e.g. developer / musician …',
  '如：要能独立完成完整功能交付': 'e.g. must be able to deliver a whole feature unaided',
  '如：改动前先拿测试基线；修复必须带验证':
    'e.g. take a test baseline before changing anything; every fix ships with verification',
  '如：阅读今日轮日志，提炼 3 条待办': 'e.g. read today\'s round log and pull out three todos',
  '如：每天整理轮日志': 'e.g. tidy the round logs every day',
  '如：引擎/hub 起不来时的排查步骤': 'e.g. what to check when the engine or hub will not start',
  '如：重启排障': 'e.g. troubleshooting a restart',
  '工程': 'Engineering',
  '架构': 'Architecture',
  '排障': 'Troubleshooting',
  '还没有技能。技能 = 一份工作流话术（skills\\&lt;名&gt;\\SKILL.md），':
    'No skills yet. A skill is a workflow prompt (skills\\<name>\\SKILL.md),',
  '关闭提示': 'Dismiss notification',
  '其他': 'Other',
  '正在读取附件…': 'Reading attachments…',
  '在浏览器打开该网页': 'Open this page in the browser',
  'API Key 已清除，已切回 Mock 模式': 'API key removed; switched back to Mock mode',
  '当前模型 API 余额用完了，任务先停在这里（已完成的进度不会丢）。':
    'The model API balance is used up, so the task pauses here — finished work is kept.',
  '充完值回来，把刚才那句话重新发一遍就能接着跑——不用重建任务。':
    'Top up, then resend that message to continue — no need to rebuild the task.',
  '回复就绪': 'Reply ready',
  '已中断': 'Interrupted',
  '当前生效 Key': 'Active key',
  '已配置': 'Configured',
  '未配置': 'Not configured',

  // ── Manual batch 1: tool cards, MCP, skills, memory, tuning ──────────
  '· 第 {n} 次': ' · run {n}',
  '第 {n} 轮': 'round {n}',
  '在文件管理器里打开': 'Reveal in file manager',
  '明细 {n} 条': '{n} detail rows',
  '· {n} 在跑': ' · {n} running',
  '· {n} 项已中断': ' · {n} interrupted',
  '进程 {n} 个 · 合计 {m} MB': '{n} processes · {m} MB total',
  '正在{action}{suffix}': '{action}…{suffix}',
  '已{action}{suffix}': '{action}{suffix}',
  '{action}已取消{suffix}': '{action} cancelled{suffix}',
  '{action}失败{suffix}': '{action} failed{suffix}',
  '缺少必填参数「{p}」——这次操作没带上它，已跳过本次执行，补上后重试即可':
    'Missing required argument "{p}" — this call did not carry it, so the step was skipped; add it and retry',
  '命令跑完了，退出码 {code}（非零 = 命令自己报了错，结果不一定可用）':
    'The command finished with exit code {code} (non-zero means it reported an error; the output may not be usable)',
  '在浏览器打开：{url}': 'Open in browser: {url}',
  '失败原因': 'Reason',
  '注意': 'Note',
  '写入': 'Written',
  '{n} 字节': '{n} bytes',
  '备份': 'Backup',
  '检索': 'Search',
  '{n} 条': '{n} results',
  '命中': 'Matches',
  '检索结果': 'Search results',
  '页面': 'Page',
  '退出码 {n}': 'exit {n}',
  '名称重复：{name}': 'Duplicate name: {name}',
  '{name}：stdio 传输需要填命令': '{name}: stdio transport needs a command',
  '{name}：http 传输需要填地址': '{name}: http transport needs a URL',
  '{name}：请求头必须是 JSON 对象': '{name}: headers must be a JSON object',
  '{name}：请求头不是合法 JSON': '{name}: headers are not valid JSON',
  '已保存 {n} 个服务器——点「应用到运行时」生效': 'Saved {n} server(s) — click "Apply to runtime" to take effect',
  '新增/更新 {n}': 'added/updated {n}',
  '摘除 {n}': 'removed {n}',
  '失败 {n}': '{n} failed',
  '{n} 个配置': '{n} configured',
  '已连接 {n}': '{n} connected',
  '异常 {n}': '{n} failing',
  '配置': 'Config',
  '还没有配置。点下面的「添加服务器」开始。': 'Nothing configured yet. Start with "Add server" below.',
  '本地命令': 'Local command',
  'HTTP 地址': 'HTTP address',
  '命令': 'Command',
  '参数（空格分隔）': 'Arguments (space-separated)',
  '地址': 'URL',
  '请求头（JSON，可空）': 'Headers (JSON, optional)',
  '已连接 · {n} 个工具': 'Connected · {n} tools',
  '连接失败': 'Connection failed',
  '未连接到运行时': 'Not connected to the runtime',
  '技能名和正文必填': 'Skill name and body are required',
  '技能「{name}」已创建，聊天里输入 /{name} 调用': 'Skill "{name}" created; type /{name} in the chat to run it',
  '不分类': 'Uncategorised',
  '返回列表': 'Back to list',
  '＋ 添加技能': '+ Add skill',
  '画像保存失败': 'Could not save the profile',
  '偏好添加失败': 'Could not add the preference',
  '操作失败': 'Operation failed',
  '用户核心画像（L3 永恒记忆）': 'Core user profile (L3 permanent memory)',
  '🧭 身份（你是谁）': '🧭 Identity (who you are)',
  '🎯 最深需求（为什么用 Agent）': '🎯 Deepest need (why use an agent)',
  '📏 核心原则（永远遵守的标准）': '📏 Core principles (standards always honoured)',
  '保存画像': 'Save profile',
  '全局唯一、每轮注入、永不过期——回答会始终贴合这里的内容。':
    'Global, injected every round, never expires — answers stay aligned with what is written here.',
  '主题加权': 'Weighted topics',
  '（共 {total} 条 · 永久 {perm} · 今日 {today}）':
    '({total} total · {perm} permanent · {today} today)',
  '还没有主题——多轮深聊同一话题会自动提炼并累积重要度（架构/方向类话题自动标永久）。':
    'No topics yet — revisiting a topic across rounds distils it and accumulates importance (architecture/direction topics are marked permanent automatically).',
  '永久': 'Permanent',
  '重要度 {n}': 'priority {n}',
  '每轮对话自动提炼总提纲；同一话题反复深聊 → 重要度累积（≥90 定性永恒，永不淘汰）。':
    'Each round distils an outline; revisiting a topic accumulates importance (≥90 becomes permanent, never pruned).',
  '偏好记忆': 'Preferences',
  '（{n} 条）': '({n})',
  '添加': 'Add',
  '对话里说"以后要…/不要…"也会自动记进来；跨会话生效，无需重申。':
    'Saying "from now on…" / "do not…" in a chat also records here; it applies across sessions, no need to repeat.',
  '长期记忆作用域': 'Long-term memory scope',
  '同一个工作区（项目）下的会话互相看见长期记忆：结论、已做改动、主题、偏好、凭证。':
    "Sessions in one workspace see each other's long-term memory: conclusions, changes made, topics, preferences, credentials.",
  '按项目共享': 'Shared per project',
  '只有本任务读得到自己的长期记忆：工作区域的记忆不注入，本任务的记录也不落进工作区域。':
    "Only this task sees its own long-term memory: the workspace memory is not injected, and this task's notes do not land in the workspace.",
  '只属本任务': 'This task only',
  '长期记忆按工作区（项目）存放——把两个会话放进同一个项目，它们就互相看得见。':
    'Long-term memory is stored per workspace — put two sessions in one project and they see each other.',
  '选「只属本任务」后读与写都收在本会话内：工作区域的记忆不注入，本任务的记录也不落进工作区域，所以以后改回共享也不会翻出这段时间的旧账。':
    'With "This task only", both reads and writes stay inside this session: the workspace memory is not injected and this task\'s notes never land there, so switching back to shared later will not dig up this period.',
  '当前：': 'Current: ',
  '已保存，即时生效（无需重启）': 'Saved; takes effect immediately (no restart needed)',

  // ── Round footer ─────────────────────────────────────────────────────
  执行失败: 'Failed',
  '{n} 个工具': '{n} tools',
  '{n} 次思考': '{n} thoughts',
  '耗时 {d}': 'took {d}',
  '{n} 秒': '{n}s',
  '{m} 分 {s} 秒': '{m}m {s}s',
  '{m} 分': '{m}m',
  '{h} 小时 {m} 分': '{h}h {m}m',
  '{h} 小时': '{h}h',

  // ── Settings panel: navigation & appearance ──────────────────────────
  关闭设置: 'Close settings',
  '模型 / Key / 端点': 'Model / key / endpoint',
  '思考 / 系统提示词': 'Thinking / system prompt',
  '长期记忆 / 画像': 'Long-term memory / profile',
  '轮次 / 预算 / 压缩阈值': 'Rounds / budget / compaction',
  深色: 'Dark',
  浅色: 'Light',
  语言: 'Language',
  界面语言: 'Interface language',
  'Real · 设置即时生效': 'Real · settings apply instantly',

  // Settings, scheduled tasks and the right dock live in en-settings.ts -- that file hit its
  // own length limit as one dictionary and is edited as a department of its own.
  ...enSettings,
  // Tool-facing and chat-facing English: same split reasoning as en-settings.ts.
  ...enTools,
  ...enChat,
  // Mobile (narrow-viewport) surfaces: pairing, mobile status bar, drawer entry points.
  ...enMobile,
  // Workspace (dashboard) and agent-identity surfaces: same departmental split.
  ...enWorkspace,
  // Skill market (P3): install/enable surfaces.
  ...enSkills,
  // Growth layer (P4): candidate experience, context usage, card history.
  ...enGrowth,
};
