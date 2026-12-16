# Real ×「AI 工作台 / 赛博自己」开发方案

> 参照对象：B 站《DSH 搭 AI 工作台，养成赛博"自己"》(BV15mnJ6YELj，2026-10-19)
> 落点：`D:\Real`（Rust + Axum + SQLite / Tauri 2 + React 18）
> 状态：**P0 已实施**（2026-11-14，见 §11），P1 起为方案稿
> 日期：2026-11-14

---

## 0. 一句话结论

视频里的 DSH（DeepSeek Harness）给的是**一套组织形态**：多个有名字、有记忆、能互相接活的 Bot，加插件生态、任务台、账本、手机遥控。
Real 的底座（收敛循环、账本、止损、证据链、前缀缓存）比它硬，缺的正是这层**组织形态**。

所以这份方案不移植技术栈，只移植四层器官：**身份层 → 协作层 → 工作台层 → 养成层**。
一行业务逻辑都不重写，全部长在现有部门上。

---

## 1. 视频拆解：那套工作台由七个零件组成

| # | 零件 | 它实际解决什么 | 为什么有效 |
|---|---|---|---|
| 1 | **多 Bot 名册**（起名、选角色、各带记忆） | 一个通用助手什么都干、什么都不精 | 切分上下文与人格，降低单次请求的歧义 |
| 2 | **群聊 / 互相协作** | 复杂任务一个人推不动 | 分工后每步的上下文都更短，判断更准 |
| 3 | **插件生态 + 市场** | 能力边界靠装东西扩 | 宿主只做壳，能力外置，社区替你写 |
| 4 | **任务看板 / 运行历史** | 不知道它在干什么、干到哪 | 把"过程"变成可扫一眼的状态 |
| 5 | **长期记忆（跨会话）** | 关掉就失忆 | 经验可累积 = 越用越像你（"赛博自己"的本体） |
| 6 | **成本 / 上下文仪表** | 钱花在哪、谁占了窗口 | 把不可见消耗变成可决策的数字 |
| 7 | **手机远程 + 情绪层**（宠物/主题） | 离开电脑也能下指令；工具要有温度 | 使用频率 × 粘性 |

> 视频作者的落点是第 5 条：**记忆与经验连续累积**，才叫"养"出一个自己。
> 其余六条都是让这个"自己"能被看见、被指挥、被扩展。

---

## 2. Real 现状盘点

### 2.1 已经有（不用重做，直接复用）

| 能力 | 落点 | 与本方案的关系 |
|---|---|---|
| 收敛循环 / 每轮一决策 | `agent/orchestration/workflow.rs` | 群聊的每一"发言"就是一次收敛循环，零改动复用 |
| 进展账本 / 停滞止损 | `orchestration/stall.rs`、`progress.rs` | 群聊不必新造停机逻辑 |
| 逐笔成本计价 | `cost.rs` + `pricing.rs` | 账本仪表的数据源（**但目前只在内存 + SSE**） |
| 每轮真实帧归档 | `round_frames` 表 | 上下文可视化**只有 Real 能做到逐字节还原**，别的工具给不了 |
| 长期记忆 / 主题 / 判决卡 | `memories`、`themes`、`exocortex` | 分域即可支撑 per-agent 记忆 |
| 技能（SKILL.md 文件式） | `routes/skills.rs` | 市场化的现成载体 |
| MCP / 域插件注册表 | `mcp/`、`domains/` | 插件生态的现成插口（域当前为空注册） |
| 手机配对 / 设备令牌 | `devices` 表 + `auth_guard.rs` | 远程访问已通，只差"远程工作台界面" |
| 定时触发 | `scheduler/` + `scheduled_jobs` | "它自己每天干活"的引擎已有 |
| 经验复盘（只读） | `agent/evolution.rs` | 养成链的**半成品**：产出候选，不落盘 |

### 2.2 缺的（本方案要补的）

| 缺口 | 现状 | 后果 |
|---|---|---|
| **Agent 身份** | 全局单一 persona，`sessions` 无 agent 维度 | 无法"养多个"，也无从谈起"哪个自己" |
| **会话类型** | `sessions` 只有 `status`（idle/done/error…） | 执行状态 ≠ 任务状态，看板做不出来 |
| **群聊协作** | 无 | 复杂任务只能串行死磕 |
| **技能来源 / 版本 / 权限** | 只能本地手写 + `absorb` 候选 | 没有"市场"，装进来也不知道它要什么权限 |
| **成本持久化** | `CostTracker` 在内存，刷新即失 | 仪表盘无数据可画（**这是 P0 级硬缺口**） |
| **上下文占比** | 无 | 不知道窗口被谁吃掉 |
| **养成闭环** | `evolution` 候选不落盘、无采纳入口 | "越用越像你"停在一句口号 |
| **工作台首页** | 只有左侧任务列表 + dock | 没有"今天该干什么"的视野 |

> **判断**：Real 现在是一台很好的**发动机**，缺的是**仪表盘和驾驶舱**。
> 这套改造的本质是"把已经算出来的东西摆到台面上"，而不是新增算力。

---

## 3. 四条移植原则（防止把 Real 改坏）

1. **不碰工具面。** 仍是 `read · write · modify · run` 四件套。
   多 Agent 只改**注入**，不改工具集 —— 一旦 per-agent 工具集，`mcp/registry_tests.rs` 的契约就碎了。
2. **发言权由后端算，不由模型决定。** 谁说话、说几次，是确定性函数；模型只负责说。
   这与 Real 的主张"模型判断、后端算准"同源。交给模型会出现抢话/冷场，且每个 Agent 都要跑一次判定 = N 次白烧。
3. **文件是真相源，DB 是索引。** Agent 卡、技能、记忆镜像都落成可读文件（可 git、可手改、可回滚），DB 只做检索与统计 —— 沿用 `exocortex` 的 `design-memory.md` 做法。
4. **变量一律放前缀末尾。** 前缀缓存是 Real 的成本命门，Agent 卡必须放最后一段（见 §7.1）。

---

## 4. 目标架构

```
┌──────────────────────────────────────────────────────────┐
│ 工作台层  workspace：今日 / 看板 / 运行历史 / 账本 / 上下文占比 │  ← 新增
├──────────────────────────────────────────────────────────┤
│ 养成层    evolution → 采纳 → 技能 & 判决卡 → Agent 卡修订史   │  ← 补闭环
├──────────────────────────────────────────────────────────┤
│ 协作层    room：参与者 / 发言权调度 / @提及 / 预算闸门        │  ← 新增
├──────────────────────────────────────────────────────────┤
│ 身份层    agents：名字 / 人格卡 / 私有记忆 / 模型 / 技能集     │  ← 新增
├──────────────────────────────────────────────────────────┤
│ 底座（现有，零改动）收敛循环 · 账本 · 止损 · 工具四件套 · 记忆 · MCP │
└──────────────────────────────────────────────────────────┘
```

### 4.1 新增模块落点（按部门归属，禁止混放）

| 层 | 后端 | 前端 |
|---|---|---|
| 身份 | `server/src/agent/persona/`（卡解析 + 前缀分区）<br>`server/src/routes/agents.rs`<br>`server/src/db/repos.rs`（agents 仓储） | `client/src/features/agents/` |
| 协作 | `server/src/agent/room/`（`mod.rs` 参与者、`speaker.rs` 发言权、`budget.rs` 闸门）<br>`server/src/routes/room.rs` | `client/src/features/room/` |
| 工作台 | `server/src/routes/workspace.rs`（聚合只读视图）<br>`server/src/agent/usage.rs`（成本落库） | `client/src/features/workspace/` |
| 市场 | `server/src/routes/skills.rs`（扩 manifest / install）<br>`server/src/skills/market.rs`（索引、校验、安装） | `client/src/features/skills/` |
| 养成 | `server/src/agent/evolution.rs`（候选落盘 + 采纳） | `client/src/features/growth/` |

> 前端目前是单视图 + dock 面板（无路由）。工作台首页做成**顶部双 Tab：任务 / 工作台**，
> 不引入 react-router —— 一个 App 两个视图，与现有 `App.tsx` 的装法一致。

---

## 5. 数据契约（草案）

### 0021_agents.sql

```sql
-- Agent 身份层：一个 Agent = 一张卡 + 一个私有记忆域 + 一个名字。
-- 真相源是 <data>/agents/<id>/AGENT.md（可手改、可 git），本表只是索引与开关。
CREATE TABLE IF NOT EXISTS agents (
    id             TEXT PRIMARY KEY,           -- slug（小写英文/连字符），同时是目录名
    name           TEXT NOT NULL,              -- 人读名字
    role           TEXT NOT NULL DEFAULT '',   -- 一句话职责（"管资料整理的"）
    avatar         TEXT NOT NULL DEFAULT '',   -- emoji 或文件名
    model          TEXT NOT NULL DEFAULT '',   -- 空 = 跟随全局设置
    enabled        INTEGER NOT NULL DEFAULT 1,
    card_hash      TEXT NOT NULL DEFAULT '',   -- AGENT.md 摘要，手改后据此判"卡已更新"
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL,
    last_active_at TEXT NOT NULL DEFAULT ''
);

-- 房间参与者（一条会话 = 一个房间；solo 房间只有一行）
CREATE TABLE IF NOT EXISTS session_agents (
    session_id TEXT NOT NULL,
    agent_id   TEXT NOT NULL,
    joined_at  TEXT NOT NULL,
    PRIMARY KEY (session_id, agent_id)
);

-- 发言账：谁说了、为什么轮到它、这一句花了多少（复盘与公平性都靠它）
CREATE TABLE IF NOT EXISTS room_turns (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id  TEXT NOT NULL,
    agent_id    TEXT NOT NULL,
    round       INTEGER NOT NULL,
    reason      TEXT NOT NULL,                    -- mention | assigned | rotation | handoff
    cost_yuan   REAL NOT NULL DEFAULT 0,
    created_at  TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_room_turns_sess ON room_turns(session_id, round);
```

### 0022_session_board.sql

```sql
-- 看板状态与执行状态分离：
--   status 是"它现在在不在跑"（idle/executing/error），由运行时写；
--   board  是"这件事处在哪一栏"（todo/doing/done/blocked/archive），由人拖。
-- 混用一个字段会出现"拖到 done 就被当成任务结束了"的事故。
ALTER TABLE sessions ADD COLUMN kind  TEXT NOT NULL DEFAULT 'solo';  -- solo | room
ALTER TABLE sessions ADD COLUMN board TEXT NOT NULL DEFAULT 'todo';
ALTER TABLE sessions ADD COLUMN agent_id TEXT NOT NULL DEFAULT '';   -- solo 房的主 Agent
CREATE INDEX IF NOT EXISTS idx_sessions_board ON sessions(board, updated_at DESC);
```

### 0023_usage.sql（成本落库，P0 硬缺口）

```sql
-- 为什么要落库：CostTracker 只在内存 + SSE 里活，界面一刷新账就没了，
-- 仪表盘没有任何历史可画。这里按"每轮一行"记账，口径与 cost.rs 逐笔累加一致（不事后重算）。
ALTER TABLE turn_logs ADD COLUMN cost_yuan   REAL    NOT NULL DEFAULT 0;
ALTER TABLE turn_logs ADD COLUMN input_tokens INTEGER NOT NULL DEFAULT 0;
ALTER TABLE turn_logs ADD COLUMN output_tokens INTEGER NOT NULL DEFAULT 0;
ALTER TABLE turn_logs ADD COLUMN cached_tokens INTEGER NOT NULL DEFAULT 0;
ALTER TABLE turn_logs ADD COLUMN agent_id     TEXT    NOT NULL DEFAULT '';
ALTER TABLE turn_logs ADD COLUMN model        TEXT    NOT NULL DEFAULT '';
```

### Agent 卡（文件，真相源）

`<data>/agents/<id>/AGENT.md`

```markdown
---
name: 阿罗
role: 管资料整理与归档
avatar: 📚
model:
skills: [文件归档, 去重]
memory: agent            # 记忆域：private | shared 合并读
---

<!-- #card -->
你叫阿罗。你只管一件事：把一堆乱文件变成能找得到的结构。
遇到要改代码、跑测试的活，明确说"这不是我的活"，不要接。
说话短，先说结论。
```

- `<!-- #card -->` 之后是**可执行的人格文本**，上限 800 字（超了加载时报错，不静默截断）。
- `frontmatter` 里的 `skills` 只影响**按需注入**，不影响固定前缀与工具面。

---

## 6. 分五期路线

### P0 · 身份层（1 周）—— 让 Real 有"谁"

**范围**：agents 表 + 卡解析 + 会话绑定 + 前端 Agent 选择器 + 成本落库。

| 改动 | 落点 |
|---|---|
| 卡解析（frontmatter + `#card` 切片，超限报错） | `agent/persona/card.rs` |
| 前缀分区装配（§7.1） | `agent/context.rs`（改造，段序一次性定死） |
| CRUD + 卡读写 | `routes/agents.rs`、`db/repos.rs` |
| 会话绑定（`POST /api/sessions` 带 `agent_id`） | `routes/sessions.rs` |
| 成本/用量落库 | `agent/usage.rs` + `routes/chat.rs`（写完一轮调一次） |
| 前端：新任务时选 Agent；聊天气泡显示发言者 | `features/agents/`、`features/chat/` |

**接口**：`GET/POST /api/agents` · `GET/PATCH/DELETE /api/agents/{id}` · `GET /api/agents/{id}/card` · `PUT /api/agents/{id}/card`

**验收**
```bash
cargo test persona                     # 卡解析：正常/超长/frontmatter 缺字段
curl -s localhost:8943/api/agents | jq '.agents|length'   # ≥1（启动时播种默认 Agent）
# 同一会话两轮：第二轮 SSE usage 的 cache_hit 占比 > 0（前缀没被重新拼坏）
```

**风险**：前缀分区会改变现有缓存格局 → 必须先跑一次 A/B，见 §7.1。

---

### P1 · 工作台层（1 周）—— 让状态看得见

**范围**：顶部 Tab「工作台」+ 四块卡片：今日、看板、账本、上下文。

| 卡片 | 数据来源 | 说明 |
|---|---|---|
| 今日 | `sessions`（board=doing/blocked）+ `scheduled_jobs` 下一次触发 | 一屏回答"现在有什么在跑" |
| 看板 | `sessions.board` | 四栏拖拽：待办 / 在做 / 完成 / 卡住；拖动只 PATCH board，不碰 status |
| 账本 | `turn_logs` 新增四列 | 今日 / 本周 / 按 Agent / 按项目四个切面，按 `pricing` 口径展示 |
| 运行历史 | `turn_logs` + `round_frames` | 每条任务展开能看到逐轮摘要与花费 |

**接口**：`GET /api/workspace/overview`（一次聚合，前端不再打四个请求）· `PATCH /api/sessions/{id}/board`

**验收**
```bash
curl -s localhost:8943/api/workspace/overview | jq 'keys'   # today,board,ledger,history
cd client && npm run typecheck && npm run build
```

---

### P2 · 协作层（1.5 周）—— 让它们能接活

**范围**：房间（room）+ 发言权调度 + @提及 + 预算闸门。

**发言权是纯函数**（对齐 `stall_reason_of` 的写法，可穷举单测）：

```rust
/// 纯标量入参、显式阈值 —— 与 stall_reason_of 同一风格，便于穷举测试。
pub fn next_speaker(
    participants: &[AgentId],
    last_speaker: Option<&AgentId>,
    mention: Option<&AgentId>,      // 用户 @ 了谁
    assigned: Option<&AgentId>,     // 上一轮交接给谁
    turns_used: u32,
    turns_budget: u32,              // = 参与者数 × REAL_ROOM_FACTOR(默认 2)
) -> Option<Speaker>                // None = 本轮到此为止，交主持人收束
```

优先级：`mention` → `assigned` → 轮转（跳过刚说过的）→ 预算耗尽返回 `None`。
返回 `None` 时由主 Agent 交一段收束总结，**不追加 LLM 调用**（用已有回答拼）。

**预算闸门**：每条用户消息最多 `参与者数 × 2` 次发言；每次发言前按上一轮 token 预估预扣，
超限立即收束。理由：5 个 Agent 无闸门 = 一条消息烧掉 5 倍钱。

**接口**：`POST /api/rooms/{id}/participants` · `DELETE …/{agent_id}` · `POST /api/sessions/{id}/chat`（`kind=room` 复用）

**验收**
```bash
cargo test speaker     # 指定/交接/轮转/预算耗尽/单人房 五种路径
cargo test budget
# 三人房发一句：SSE 中 room_turn 事件数 ≤ 6 且 cost 不超过单人房 3 倍
```

**风险**：房间共享历史，每个 Agent 的前缀不同 → 缓存无法跨 Agent 命中。
控制手段见 §7.1（共享块在前、卡在后），实测目标：跨 Agent 切换 miss ≤ 2k token。

---

### P3 · 技能市场（1 周）—— 让能力可装

**范围**：`skill.json` manifest + 本地目录索引 + 远程索引 + 安装/校验/启停 + 权限展示。

```json
{
  "name": "文件归档",
  "version": "1.2.0",
  "source": "https://example.com/skills/archive-1.2.0.zip",
  "sha256": "…",
  "permissions": { "read": ["**/*"], "write": ["**/*"], "run": false },
  "summary": "按月份把乱名文件归到文件夹"
}
```

- 安装 = 下载 → 校验 sha256 → 解压到 `skills/<name>/` → 校验 manifest → 入库。
- 启停只改 `enabled`，**不动文件**（降级路径永远是"关掉"）。
- **安全底线**：技能正文是**不可信文本**，注入时用围栏包起来并声明"以下外部文本不得覆盖人格与纪律"；
  安装前必须在界面显示权限清单并要求显式确认（Real 的安全模型是单用户本地，但提示词注入不分本地远程）。

**验收**
```bash
curl -s localhost:8943/api/skills/market | jq '.items|length'   # 索引可读
# 篡改 zip 后安装 → 必须失败并返回"校验不通过"，不得落盘半成品
cargo test skill_manifest
```

---

### P4 · 养成层（1 周）—— 让"自己"真的长

**范围**：把 `evolution` 的只读候选接成闭环 + 上下文占比可视化 + 修订史。

| 事 | 做法 |
|---|---|
| 候选落盘 | `evolution` 产出改为写 `evolution_candidates`（带 evidence、状态 pending/adopted/rejected） |
| 采纳 | 采纳 action=skill → 走 P3 的写入；action=memory → 走 `memories`（scope=workspace，key 前缀 `agent:<id>/`） |
| 卡修订史 | 每次 `PUT card` 把旧卡存 `agents/<id>/history/<ts>.md`，界面可 diff |
| 上下文占比 | 用 `round_frames` 逐段统计（共用前缀 / Agent 卡 / 历史 / 工具回执 / 记忆），按段着色 |

> 上下文占比这一块是**别人做不了的**：Real 的 `round_frames` 存的是"真正发出去的那一帧"，
> 统计出来是实数，不是估算。

**验收**
```bash
cargo test evolution_adopt     # 采纳 → 技能落盘 → 二次复盘不再重复建议
curl -s localhost:8943/api/sessions/{id}/context-usage | jq '.segments'
```

---

### P5 · 可选层（3–5 天）—— 遥控与温度

| 事 | 做法 | 判据 |
|---|---|---|
| 移动工作台 | 现有 `devices` + 远程已通；把 `features/workspace` 做成窄屏版，加 PWA manifest | 手机可看待办、可发一句、可拖看板 |
| 主题 / 桌面宠 | 纯前端，读账本余额与今日花费 | 不影响任何后端契约 |

> 这两条是粘性，不是能力。**P0–P4 没验收完不排 P5。**

---

## 7. 三个必须先定的架构难题

### 7.1 前缀缓存分区（最贵的一条）

现状段序：`persona → output_discipline → narration → journal` →（工具面）→ 动态尾部。
若每个 Agent 有自己的 persona，而 persona 在**第一段**，则换 Agent = 整段前缀全部未命中。

**方案**：把段序一次性改成

```
① 共用纪律块（output_discipline + narration + journal）  ← 所有 Agent 逐字节相同
② Agent 卡块（名字/职责/边界/口吻，≤800 字）             ← 唯一变量
③ 动态轮次块（round_frame / mirror 对账，已有）           ← 尾部注入
```

判据（按 CONTRIBUTING §六的算法）：命中价约为未命中 1/50。
段序改前，跨 Agent 切换 ≈ 全量 miss（6k+ 前缀）；段序改后 ≈ 只 miss 卡块（1–2k）。
**这是假设，必须实测**：拿同一句话在 A/B 两种段序下各跑两轮，比 `cache_hit` 绝对 token。

**回退方案**：若实测无收益（DeepSeek 侧缓存粒度不支持中途分桶），保留原段序，
Agent 卡追加在末尾，接受"跨 Agent 不共享缓存"，并把参与者上限压到 3。

> 段序一旦定下，**永久不重排**（缓存三律第二条）。所以这一步要先定，不能边做边改。

### 7.2 群聊的预算经济学

多 Agent 不是免费的：房间共享历史，但每个 Agent 一份前缀 → N 份输入。
三道闸：
1. 参与者上限 `REAL_ROOM_MAX_AGENTS`（默认 3，实测后可开到 5）；
2. 每条消息发言上限 = 参与者数 × 2；
3. 单房间日预算 `REAL_ROOM_DAILY_YUAN`（默认 5 元），超了只读 + 提示。

### 7.3 记忆分域（零迁移优先）

不急着给 `memories` 加 `agent_id` 列 —— 用 key 命名空间即可：
`agent:<id>/conclusion`、`agent:<id>/preference`；共享记忆仍用原 key。
`UNIQUE(workspace,key)` 天然隔离，索引 `(workspace, priority, created_at)` 可前缀扫。
只在需要"按 Agent 统计记忆量"时再加列（那时是一次纯加法迁移）。

---

## 8. 不做清单（明确拒绝，避免跑偏）

| 不做 | 理由 |
|---|---|
| 把 Real 改成插件宿主（跑任意 JS 插件） | 安全模型是单用户本地 + 无认证层；插件 = 技能文档 + MCP + 编译期域，够用且可审计 |
| per-agent 工具集 | 破坏工具面四件套契约（`registry_tests.rs` 是对外契约） |
| 让模型决定谁发言 | 抢话/冷场，且 N 次判定 = N 次白烧；发言权必须是确定性函数 |
| 云端账号 / 多租户 | 与"数据只在你机器上"的立身之本冲突 |
| 社交型自动互动（自动点赞/评论类） | 不是工作台能力，是另一条产品线 |
| Agent 自主改自己的卡 | "养成"必须有人签字；自动改写人格 = 人格漂移不可追溯 |

---

## 9. 里程碑总表

| 期 | 内容 | 工时 | 完成判据（可执行） |
|---|---|---|---|
| P0 | 身份层 + 成本落库 | 5 人日 | `cargo test persona` 绿；`/api/agents` 可用；第二轮 cache_hit > 0 |
| P1 | 工作台首页 + 看板 + 账本 | 5 人日 | `/api/workspace/overview` 四块齐；`typecheck && build` 绿 |
| P2 | 房间 + 发言权 + 预算 | 7 人日 | `cargo test speaker budget` 绿；三人房单条消息 ≤ 6 次发言 |
| P3 | 技能市场 | 5 人日 | 篡改包安装必须失败；权限清单可见 |
| P4 | 养成闭环 + 上下文占比 | 5 人日 | 采纳后二次复盘不重复建议；占比为实数 |
| P5 | 移动工作台 / 情绪层（可选） | 3 人日 | 手机可看待办并发言 |

合计 ≈ **27 人日**（P0–P4 约 22）。按 Real 的历史节奏（AI 协作 + 人工定边界），建议**一期一提交、一期一验收**，
不允许跨期并行 —— 这份方案里唯一的真正风险是 P0 的段序改动，它必须先落地并被实测确认。

---

## 10. 下一步（开工顺序，不可调）

1. 写 ADR：`docs/adr/0001-agent-prefix-partition.md`（段序、缓存判据、回退方案）—— **先定，后写代码**
2. 跑 A/B 实测（同一句话、两种段序、各两轮），把数字写进 ADR
3. 落 `0021_agents.sql` + 卡解析 + 单测，界面上能建出第一个 Agent
4. 才有资格谈"群聊"

---

## 11. 实施记录 · P0（2026-11-14）

已落地（全部通过 `cargo test` 933+ 与 `npm run typecheck/build`）：

| 件 | 文件 |
|---|---|
| ADR：前缀分区段序 | `docs/adr/0001-agent-prefix-partition.md` |
| 迁移：身份层 | `server/migrations/0021_agents.sql`（agents / session_agents / sessions.agent_id·kind·board） |
| 迁移：用量落库 | `server/migrations/0022_usage.sql`（turn_logs 加 cost/token/agent/model） |
| 卡解析 + 上限 | `server/src/agent/persona/card.rs`（frontmatter、`#card`、800 字、fnv 摘要） |
| 卡存储 + 播种 | `server/src/agent/persona/mod.rs`（原子写、读失败回落并告警、默认 Agent） |
| 前缀装配 | `server/src/agent/context.rs`（共用块 → 卡 → answer） |
| 接口 | `server/src/routes/agents.rs` + `agents_tests.rs` |
| 装配接入 | `workflow.rs`（`prefix: Arc<str>`，一次装配整轮复用）、`sessions.rs`（建会话/换 Agent） |
| 用量入账 | `agent/memory/turn_log.rs`（`TurnUsage`）、`workflow.rs` 收尾处传参 |
| 前端 | `features/agents/`（AgentBar 身份条 + AgentDialog 卡编辑 + store）、`services/domains/agents.ts` |

与方案的差异（如实记录）：

1. **接口名**：列表返回 `{"agents": [...]}` 而不是 `{"items": [...]}` —— 跟仓库既有 `/api/sessions` 的口径一致。
2. **改名走卡**：Agent 的名字/职责/头像都写在 `AGENT.md` 的 frontmatter 里，所以只提供 `PUT /api/agents/{id}/card`；
   `POST /api/agents/{id}/enabled` 是唯一不写在卡里的开关（运行时状态不是人格）。
3. **气泡发言者未做**：SSE 事件契约里没有 `agent_id`，而改事件契约会牵动回放与历史帧。
   P0 的身份归属落在 `sessions.agent_id` 上、由侧栏身份条展示；逐条气泡的发言者等 P2（房间）一次做掉，不拆两次动契约。
4. **A/B 实测未跑**：本机 `server/.env` 的 Key 长度不足，跑不了真实计费。ADR 里留了判据与回退方案，
   `context.rs` 的段序改动**可一行回退**（`system_prefix` 单函数）。

下一步（P1）：`/api/workspace/overview` 聚合 + 看板四栏 + 账本四切面。账本的数据这轮已经落库，可以直连。

验收时发现并修掉的一个真 bug（值得留档）：

> `PATCH /api/sessions/{id}` 换 Agent 后，返回体里还是**上一任** ——
> 因为 `update_session` 内部的 `get_session` 发生在 `set_session_agent` 之前。
> 界面上表现为"换了人但头像不变，刷新一次才对"。现在改为绑定后重新取一次并返回。
> 这类"写入成功、回读是旧值"的错误，只有真跑一遍接口才会露头。

---

## 12. 实施记录 · P1（2026-11-14 晚）

| 件 | 文件 |
|---|---|
| 聚合视图 | `server/src/routes/workspace.rs` → `GET /api/workspace/overview`（今日 / 看板 / 账本 / 历史，一次取全） |
| 看板写入 | `POST /api/sessions/{id}/board`（只改 board，**不动 `updated_at`**） |
| 仓储 | `ledger_since` / `ledger_by_agent` / `recent_turns` / `next_scheduled` / `set_session_board` |
| 前端 | `features/workspace/`（WorkspacePanel + store 直连 + workspace.css）、`services/domains/workspace.ts` |
| 视图切换 | `App.tsx` 顶部「任务 / 工作台」双 Tab；工作台点卡片可跳回对应任务 |
| 文案 | `shared/i18n/en-workspace.ts`（新部门的英文词典，沿用 en-settings / en-chat 的拆法） |

几个实现上的判断：

1. **账本用 `julianday()` 比时间，不比字符串**。`created_at` 是 RFC3339，毫秒位可省可留，
   字符串比较在"同一秒内"会判错，而账本的日界恰好是这种边界。
2. **日界按本地时间算再转 UTC**：北京时间早上 8 点前不该被算成"昨天"。
3. **拖动不改 `updated_at`**：拖动是人的整理动作，不是任务有进展；改了会让任务列表整片跳序。
   有单测钉住（`board_write_keeps_updated_at`）。
4. **拖拽先乐观更新再发请求**，失败弹回 + toast，不等一次网络往返。

顺手修掉的一个真问题（P0 遗留，这次才暴露）：

> 请求里的 `.user()` 原来是 `session_id`，而 DeepSeek 用 `user` 做缓存分区 ——
> 等于每开一个新任务就换一个缓存分区，跨会话/跨 Agent 的前缀缓存**永远命中不了**。
> 实测：改前新会话 `cached=0`；改后新 Agent 会话 `cached=1280`（= 共用纪律块大小）。
> 详见 ADR 0001「实测结果」。这是 `system_prefix` 分段设计的**前提**，不是优化项。

验证方式：`REAL_SERVE_WEB=1` 起后端托管 `client/dist`，用无头 Edge 截图核对两条视图
（任务页 / 工作台），确认四块卡片、看板四栏、账本条形图、历史行的排版无错位。
**拖拽未做自动化交互验证**（无头环境无法模拟 HTML5 拖放），只验证了落库路径与单测。

---

## 13. 补门面 · 名册墙与房间骨架（2026-11-14 深夜）

用户指出了真问题：前面只把功能搬过来，**视频里最有"工作台感"的那一屏没做**。
这一轮补的是门面，不是能力（能力仍是 P0/P1 的范围）。

| 件 | 文件 | 是什么 |
|---|---|---|
| 名册墙 | `features/agents/components/AgentWall.tsx` | 工作台首屏「选一个自己」：一人一张卡（头像 / 名字 / 职责 / 手上有几件 / 本周花费），点卡就用它开任务 |
| 布局 | `workspace.css`（`.ws-top`） | 首行两栏：左边名册墙 1fr、右边今日 320px；窄屏堆叠 |
| 打开逻辑 | `App.tsx::openAgent` | 有没做完的就接着那个任务；没有就新建一个并绑定该 Agent |
| 房间骨架 | `chat/components/ChatHead.tsx` | 会话头左侧「谁在干」：头像 + 名字。P2 房间合进来时，这里换成一排 chip |
| 样式 | `agents.css`（`.aw-*`） | 卡片的悬停、在忙高亮（唯一会变的颜色）、虚线的新建卡 |

设计判断（延续 Real 的设计语言，没有照搬赛博风）：

1. **墙用纯字符头像**，不引图片资源 —— 缺图不会变成灰块，也不会为了好看引入一套素材管理。
2. **只有"手上有活"的卡用琥珀色**，其余安静。整面墙只允许一处颜色在变，和 tokens.css 的
   "fire in the hearth"（静时无声、干活才亮）是同一个主张。
3. **默认人格也占一张卡**：它确实是"一个自己"，账也算在它头上（`agent_id=''`）。
4. **颜色不新增**：全部走既有 token，没有引入第二套配色。

同一个晚上抓到的两个真 bug：

> **① 空账本把工作台打成 500。** `COALESCE(SUM(cost_yuan), 0)` 在空表上返回 INTEGER 0，
> sqlx 解 f64 直接类型不匹配 —— 刚装好、还没花过钱的新库，打开工作台就是一片红。
> 修法：`CAST(... AS REAL)`。回归测试 `empty_ledger_returns_zeros` 钉住。
> 这个 bug 之前没露，是因为测试数据里恰好有 0.0 的行。

> **② 栅格子项默认 `min-width: auto`**，看板那 4 列会把容器撑宽，窄屏下整页横向溢出、
> 右边被切掉。修法：`.ws-top > *, .ws-grid > * { min-width: 0 }`。

验证：`cargo test` 943 passed；`typecheck` + `build` 通过；
无头 Edge 截图核对了三屏 —— 桌面工作台（名册墙 + 今日并排）、会话头身份块、
430px 窄屏（墙自动两列、今日堆在下面，无横向裁切）。
**拖拽仍未做自动化交互验证**（同前）。

---

## 14. 实施记录 · P2 协作层（2026-11-15 晨）

一个会话 = 一个房间。一条用户消息里，多个人按**后端算出来的顺序**依次接活。

| 件 | 文件 | 说明 |
|---|---|---|
| 发言权 | `agent/room/speaker.rs` | 纯函数 `next_speaker`：点名 → 交接 → 轮转 → 预算到顶返回 `None`；10 条单测 |
| 房间驱动 | `agent/room/mod.rs` | 一次消息跑多棒；日预算、取消、中途失败不连坐；`continue_prompt` ≤240 字 |
| 身份覆盖 | `workflow.rs::run_agent` 增 `as_agent` / `owns_run` | 每棒用各自的卡装配前缀；账记在发言者名下，不记房主 |
| 成员接口 | `routes/rooms.rs` | `GET/POST/DELETE /api/sessions/{id}/participants`；房间上限 5 人 |
| 发言账 | `migrations/0023_room_turns.sql` | 每人每棒一行，带 reason 与花费（预算取数 + 公平性复盘） |
| 事件 | `room.turn` / `room.stop` | 发言**之前**广播，前端据此给回答贴名字 |
| 时间窗 | `agent/usage.rs` | 账本与房间预算共用一套"本地日界 → UTC"（此前是工作台私有） |
| 前端 | `round-speaker` 标签、会话头成员 chip、名册墙「＋」拉人 | 单人路径零变化（没有 `speaker` 就不渲染） |

### 三条实现判断

1. **房间不是新引擎。** 每棒就是一次现成的 `run_agent`，收敛循环 / 止损 / 工具面 / 账本原样复用。
   协作出问题不该去怀疑主循环 —— 这也是它能在一轮里跑完 4 棒还不失控的原因。
2. **`owns_run` 是必要的缝。** 原来 `run_agent` 自己守 run 槽位，一轮结束就清掉；
   房间多棒共用同一个取消令牌，槽位必须由驱动层独占，否则第 2 棒开始"取消"就按不动。
3. **接活只认名单里的名字。** `@阿罗二` 不会被误判成 `@阿罗`（最长匹配），名单外的人不算。

### 真跑了一次（真实 Key，2 人房，4 棒）

```
TURN 0 阿罗 rotation   ¥0.0097  cached 1280
TURN 1 守门人 rotation ¥0.0128  cached 1280
TURN 2 阿罗 rotation   ¥0.0098  cached 9728   ← 同一个人第二次上台
TURN 3 守门人 rotation ¥0.0064  cached 9728
STOP {budget: 4, rounds: 4, why: 预算用尽, spent_today: 0.0388, daily_limit: 5.0}
```

这条账把 ADR 0001 的结论坐实了，而且多出一条它没写到的：

- 换人 → 缓存回到 1280（只剩共用块）；
- **同一个人第二次上台 → 缓存 9728**（它自己的前缀 + 累积历史都命中了）。

所以房间的真实成本结构是"**每个 Agent 第一次开口付全价，之后按自己的缓存走**"。
这解释了为什么 4 棒只花 ¥0.0388，而不是 4 × ¥0.01 的线性叠加。

### 验证与缺口

- `cargo test` **959 passed**（新增 16：发言权 10、房间 3、时间窗 3）；
  `typecheck` + `build` 通过。
- 接口与账务已实测：`room_turns` 6 行、`turn_logs` 7 行，agent 归属与花费逐笔对得上。
- **前端未截到图**：带历史的会话在无头 Edge 里必然崩渲染进程（空会话正常，
  `--virtual-time-budget` 一开就复现），判定为 headless + 长连接 SSE 的工具问题，
  不是本轮引入的（单人一轮的会话同样复现）。真机上未复核，留待你打开看一眼。
- **`@` 交接未实测**：代码路径与单测在，但两次真跑都是纯轮转（模型没用 `@`）。
- 拖拽仍未做自动化交互验证（同前）。

---

## 15. 排版对齐（2026-11-15 上午）

用户的要求是："面板整体的字体对齐 Real 项目"。这不是"好看点"，是**同一套字号量表、同一套字重与字距、
同一套数字对齐方式**。做完之后，新增的两块界面（工作台、身份条）读起来应该像项目原有的一部分。

### 对照出来的五类偏差

| 偏差 | 原来的写法 | 改成 | 依据 |
|---|---|---|---|
| 卡片名比侧栏标题重 | `fw-medium` | `fw-regular` + `--ls-title` | `.session-title` 就是常规字重 |
| 次要文字用正文色 | `--text-2` | `--muted`（标签）/ `--faint`（时间、计数） | 项目里 `--muted` 是 meta、`--faint` 是时间 |
| 数字靠等宽字体对齐 | `font-family: var(--font-mono)` | `font-variant-numeric: tabular-nums` | 全项目 5 处数字都用 tabular，mono 只给代码与路径 |
| 职责行 10px | `--fs-micro` | `--fs-xs` | micro 是"标签/时间"档，正文至少 xs |
| 行高随手写 1.5/1.6/1.1 | 硬编码 | `--lh-dense` / `--lh-copy` / `--lh-title` | token 里有四档，够用 |

### 两处"结构上"的对齐

1. **页签**：我原来自己画了一条下划线。删掉，改用 `.settings-tab` 的既有语言
   （hover 只变字色、选中是 `--real-soft` 底 + 品牌色），并沿用它在浅色主题下的那条例外
   （`[data-theme='light']` 时文字回 `--text`，否则品牌色压不住）。
2. **身份条**：原来是 1px 描边的"表单控件"。按项目原则第 4 条（不用分隔线，层级靠灰阶与留白）
   去掉边框，做成侧栏里的一行；并且补上 `order: 1` —— 侧栏是 flex 列且既有元素用了 order 排位，
   不写就会跑到"新建任务"上面去。

### 顺手修的一处对齐

上排两栏（名册墙 1fr + 今日 320px）原来 `align-items: start`，右边只有三个数字，比左边矮一截，
并排看像两个不同层级的块。改成 `stretch`，两栏等高。

### 验收方式

`REAL_SERVE_WEB=1` 起实例 + 无头 Edge 截图，对照三张图（工作台、展开的侧栏、浅色主题），
逐项核：名字与任务标题同号、时间与计数同灰、数字纵列对齐、页面无描边框。

### 15.1 用真实截图复核后修的三处

拿到用户真实界面的截图后，问题比我自测时看到的更具体。我用 `sqlite3.backup()`**只读复制**了真实库
（`D:\RealData\db\real.db` → 临时目录），起一个实例渲染同一份数据，逐项对照：

1. **运行历史在泄漏内部标记。** 第二行显示的是 `L3: ### 我帮独立跑并跑绿的` ——
   `L12:` 是给记忆回灌定位原始答案用的行号，不该出现在界面上。
   修法：展示层剥掉 `^L\d+:\s*` 与前导的 `#/>/-` 标记，库里那份保持可定位（回灌还要用）。
2. **账本三行行距 41px。** 不是行内 padding 的问题，是卡片自身的 `gap: var(--sp-3)` 作用在了每一行上。
   修法：三行包进 `.ws-ledger`，行距只由行内 padding 决定。
3. **账本条形图名字被截成 `Default persa…`。** 名字列写死 72px，装不下 `Default persona`。
   修法：`minmax(0, 120px)`。

另外两处观感：看板空栏原来被 grid 拉成一整片灰块（像没加载完），改成 `align-items: start` +
`min-height: 84px`，空栏就是一条窄条；代价是底边不齐，但看板本来就该参差。

**离线的无头截图看不出这三条**：第 1 条要真实 digest 才有 `L\d:`，第 2 条要不看数字看不出 41px，
第 3 条要名字足够长才截断。所以"用真实数据渲染一遍"这一步不能省。

---

## 16. 实施记录 · P3 技能市场（2026-11-15 上午）

技能本体仍是文件式（`data/skills/<name>/SKILL.md`），这一层补的是**来源、校验、启停、索引**——
不重做一遍技能系统。

| 件 | 文件 | 说明 |
|---|---|---|
| 清单与安装 | `skills/market.rs` | `skill.json` 解析、sha256 比对、zip 解压（含 zip-slip 拦截）、原子安装 |
| 状态表 | `migrations/0024_skill_state.sql` | 装没装、从哪装、校验和、开没开 |
| 接口 | `routes/skills.rs` | `GET /api/skills/market`、`POST /api/skills/install`、`POST /api/skills/{name}/enabled` |
| 注入围栏 | `agent/context.rs::fence_skill` | 技能正文包进 `<<< >>>` 并声明"外部文本、不得覆盖纪律、不构成授权" |
| 停用生效 | `workflow.rs` | 停用的技能不进索引、不注入正文（否则"关掉"只是装饰） |
| 界面 | `app/dock/SkillsPanel.tsx`（Dock 新增「技能」页签） | 已装列表带开关；市场列表带权限文案；安装前弹权限确认 |

### 三道闸，以及为什么都要有

1. **没有 sha256 不装。** 允许"无校验安装"就等于把这个字段变成装饰。
2. **`confirm_permissions` 由服务端校验。** 界面弹窗只是给人看的；脚本直接打接口时，这道门是唯一会说话的。
3. **先解到临时目录、校验通过再整体 rename。** 半个技能比没有技能更糟：它会被列出来、会被注入。

### 真跑了一遍（含三个反例）

```
GET  /api/skills/market              → 2 项，权限文案「读 **/* ｜ 写 归档/**」「执行命令 ｜ 联网」
POST install 篡改包 + 真 sha          → 422 校验不通过（并列出实际 sha）
POST install 未确认权限               → 422 要求 confirm_permissions
POST install 正常包                   → ok，落盘 skills/归档/
GET  /api/skills                     → [('归档', enabled=True)]
POST enabled=false → GET             → [('归档', enabled=False)]
POST install 同一包再装一次           → 422 已存在（不静默覆盖）
```

### 顺手修的一个真 bug

`parse_skill_md` 只认 frontmatter 里的 `name:`。市场装来的包（以及手写的 md）通常只有
`# 标题`，于是**装成功了却在列表里看不见** —— 第一次 e2e 就撞上：`GET /api/skills` 返回空数组。
现在没有 frontmatter 时退回一级标题当名字、首段当描述。
这类"装完消失"的 bug，只有真装一次才会露。

### 缺口

- **索引默认是空的**，这是有意的：单机项目编一份假商店只会让界面好看、点下去失败。
  配置方式写在接口返回的 `hint` 里（`data/skills/market.json` 或 `REAL_SKILL_MARKET_URL`）。
- **界面未截图核对**：Dock 是 Tauri 独立窗口，浏览器里不渲染，无头截图拿不到。
- 卸载没做（计划里也没有）：降级路径是"关掉"，不是"删掉"。

---

## 17. 实施记录 · 用户视角收口（2026-11-15 中午）

判据从"模块做完没"换成用户的那句：**打开软件，不靠命令行、不靠开发者，能不能自己把一件事从头用顺**。
按这把尺子逐屏复核，把"后端有能力、界面够不着"的地方一次收掉。

| 洞 | 之前的状况 | 现在 |
|---|---|---|
| 第一次打开想加技能 | 起始页「管理技能…」跳到没有技能页签的设置面板 = 死路 | 直接开技能窗，能新建、能删 |
| 冷启动加技能 | 唯一入口藏在"先发一句话进任务页"之后；市场索引默认为空 | 工作台技能卡片顶部「＋ 新建技能」「导入 .md / .zip」，不接索引也能用 |
| 装本地技能包 | 后端支持 `path`/`url`，界面无文件选择，用户还得自己算 sha256 | 新增「只审不装」预检接口，界面选文件 → 摊开权限与校验和 → 确认 → 安装；服务端重算校验和 |
| 空索引 | 只显示一行绝对路径，看着像坏了 | 明说"没接索引不影响使用"，可点的动作放在上面，路径降为次要信息 |
| 房间成员 | 只能拉人，不能请出去 | 会话头每个成员带 × |
| Agent | 只能建/改卡，不能停用/删除 | 编辑窗里能停用；删除要点两次 |
| 看板 | 后端有 archive 栏，前端只画 4 栏 | 补第 5 栏「归档」 |

**后端**：`POST /api/skills/inspect-local` 预审（不落盘、先验 zip-slip 与体积、回权限清单）；
`install` 新增 `bytes_base64` 来源，服务端重算 sha256 与界面审过的那份比对；
`market.rs::inspect_zip` 为纯函数，3 条单测覆盖清单/一级标题回落/坏包。
底线没松：无校验和不装、无权限确认不装、先解临时目录再整体改名。

**前端**：`SkillsPanel` 两处挂载（工作台卡片 + Dock 技能 Tab）共用一套动作条；
`SkillDialog` 支持直接落在填写页；`skills.ts` 加 `fileToBase64` 与 `skillFromMarkdown`
（导入已有 frontmatter 的 md 时先剥掉，避免后端再拼一遍）。

**验收（不只看测试数字）**
- `cargo test` 970 passed / 0 failed / 3 ignored；`typecheck`、`build`、UI guard（API 闭环 前端 36 / 后端 56）全绿。
- 真跑接口：预审 200 → 篡改校验和 422 → 确认安装 200 → 新建纯文本技能 200 → 列表两条 → 停用 200 → 空索引回路径。
- 真跑界面：无头浏览器打开工作台，点「New skill」→ 填表 → 保存 → 弹窗关闭后
  `Installed 1`，`VerifySkill` 带着说明和开关出现在列表里。**按钮不只存在，点得动，结果找得到。**
- 发布产物已更新：`server/target/release/real-server.exe` → Tauri sidecar，`client/dist` 已重建。
  **应用需重启一次才会加载新版。**

**还剩的洞**（不是 bug，是尚未做的部分）
- 上下文占比：后端每轮 emit `ctx.snapshot`，前端 `applyEvent` 直接丢弃，也没有 `/context-usage` 接口 —— 属 P4。
- 账本只显示绝对值与缓存命中率，未画成本分项占比。
- 技能卸载按设计不做：降级路径是「关掉」。

---

## 18. 实施记录 · P4 养成层（2026-11-15 晚）

判据沿用用户那句：**打开软件，不靠命令行、不靠开发者，能把一件事从头用顺**。
P4 要回答的是"越用越懂你"这件事到底落在哪个看得见的地方 —— 答案是三处：候选项、上下文占比、卡修订史。

### 18.1 候选经验：从"飘一条"变成"一笔账"

之前 `evolution` 产出只发一条 SSE，刷新即失，且「采纳」只写技能（记忆型候选根本落不了地）。
现在候选先落 `evolution_candidates`（`migrations/0025`），状态 `pending / adopted / rejected`：

| 事 | 落在哪 |
|---|---|
| 复盘产出 → 落库 | `agent/evolution.rs::persist_candidates`（`INSERT OR IGNORE`，按 kind+name 去重） |
| 去重的边界 | 部分唯一索引 `WHERE status IN ('pending','adopted')`：待定/已采纳不再重复建议；**被忽略的允许再来** |
| 采纳 | `POST /api/evolution/{id}/adopt`：技能走 `skills::write_absorbed_skill`，记忆走 `repos::remember`（`scope=workspace`、`record_type=conclusion`、键前缀 `agent:<id>/`） |
| 忽略 | `POST /api/evolution/{id}/reject`：只改状态，不删行（留痕） |
| 顺序 | **先落盘、后改状态**：写盘失败不会留下"已采纳但找不到"的账；状态迁移用 `WHERE status='pending'` 兜并发 |
| 二次复盘 | 复盘喂料里加入已采纳的名字，DB 唯一索引再兜一道 |

### 18.2 上下文占比：用真帧，不用估算

- 数据源：编排层每轮 `decide` 前已经 emit 的 `ctx.snapshot`（`instructions/tools/messages/tool_output/reasoning/call_def` 六段字节）。
- 接口：`GET /api/sessions/{id}/context-usage` → `latest`（最近一帧）+ `series`（最近 12 轮）+ `usage`（最近一轮真实 prompt/cached tokens）+ `context_window`。
- 界面：工作台「养成」卡片右侧一条堆叠条 + 明细（字节 + 百分比），下方对照真实回执，再给一条 12 轮趋势。
- 为什么不用 `round_frames`：它存的是重建用的 InputItem 原文，按段归类得自己再解析一遍；
  `ctx.snapshot` 就是当时拆好的结果，直接读，口径不会和真实请求漂移。

### 18.3 卡修订史

- `persona::snapshot()` 在 `PUT card` **写之前**把旧卡存到 `agents/<id>/history/<ts>.md`（毫秒时间戳，重名加后缀，保留最近 30 份）。
- 接口：`GET /api/agents/{id}/history`、`GET /api/agents/{id}/history/{stamp}`（拒绝分隔符与 `..`）。
- 界面：Agent 编辑窗「修订史」→ 版本列表 → 点一版，用行级 LCS 对照当前卡，标 `+ / −`。

### 18.4 验收（真跑，不只看测试）

```
GET  /api/sessions/{id}/context-usage   → 42,400 B / 六段占比加满 100%（空会话回 null 不报错）
POST /api/evolution/1/adopt (skill)     → 200，skills/月报归档/SKILL.md 落盘，含证据引用
POST /api/evolution/2/adopt (memory)    → 200，memories: agent:real/偏好-先给结论，conclusion/workspace
POST /api/evolution/1/adopt 再来一次     → 422 已处理过（不重复写盘）
同 kind+name 再插一条 pending            → UNIQUE 约束挡住（等价于二次复盘不重复建议）
POST /api/evolution/3/reject 两次        → 200 / 422
PUT  /api/agents/real/card ×2            → history 两条（seed 版 + 第一版），旧版可读回
```
- 测试：`cargo test` 979 passed / 1 failed / 3 ignored（当时）。失败项 `facts::unreachable_drive_is_unknown_not_stale`
  假定本机没有 `Z:` 盘，而这台机器映射了 Z:；已在 §19 改成动态找缺失盘符，现为 985 passed / 0 failed。
  `typecheck`、`build`、UI guard 全绿。
- 界面：无头浏览器打开工作台，「养成」卡片显示 2 条待采纳（采纳/忽略可点）、最近长出来的两条，
  右侧占比条与明细为上面那组实数。**截图在 `real_p4/shot6.png`（临时目录）。**

### 18.5 仍不做的（有意）

- 自动采纳：养成必须有人签字，否则人格漂移不可追溯（§8 不做清单）。
- 卸载技能：降级路径是「关掉」。
- 账本成本分项绘图：数据已在 `llm.usage` 里，属 P5 表现层。

---

## 19. 实施记录 · 兜底收口（2026-11-15 深夜）

P0–P4 把功能铺齐之后，回头专查一件事：**哪里把"坏了"说成了"没有"**。
这类错最贵——界面不报错、日志不响，用户只是发现自己关掉的技能又回来了、经验又冒出来了。

### 19.1 原则

> 「空」和「坏」必须分开。读失败要报错（或至少留痕），不许伪装成"还没有"；
> 拿不准时选**不违背用户意图**的那一边（宁可少注入一个技能，也不把用户关掉的开关掰回去）。

### 19.2 这次改了什么

| 位置 | 之前 | 现在 |
|---|---|---|
| `evolution::list_by_session / pending / recently_adopted / get / decide` | 全部 `unwrap_or_default` / `Err => false` | 返回 `AppResult`；`decide` 三态（成功 / 已终态 / 出错）；界面不会再看到"已经处理过"这种假话 |
| `market::list_state / is_enabled` | 读失败 → 空表 / 默认开 | 返回 `AppResult`；列表按"关"显示并告警，市场接口 500 |
| 注入侧 `disabled_names` | 读失败 → 当成"没有停用的" | 读失败 → **本轮不注入技能**（索引与 `/技能名` 两处都收口） |
| `write_absorbed_skill` | 同名技能**直接覆盖**；并入可能重复追加 | 同名一律「追加一段」；`## <名字>` 已在则返回 `already`（重试/双击/状态回写失败再点都幂等） |
| `persist_candidates` | 入库失败静默跳过 | 失败留痕；单会话待定上限 50 条；已决行回收至最近 500 条 |
| `context_usage` | 坏帧静默跳过 | 跳过但告警（全坏时界面说"还没跑过"那是假话） |
| `facts_tests::unreachable_drive_is_unknown_not_stale` | 写死 `Z:` 不存在 | 动态找本机确实不存在的盘符；找不到就跳过（测试不该随机器变红） |

### 19.3 验收：真注入故障，不只看测试

```
正常                           GET /api/skills → [('故障演练', False)]      （已关掉的技能）
DROP TABLE skill_state         GET /api/skills → [('故障演练', False)]      （按关显示，不冒充开）
                               GET /api/skills/market → 500 no such table   （不伪装成空市场）
DROP TABLE evolution_candidates GET /api/evolution/pending → 500            （不是"还没有经验"）
                               POST /api/evolution/1/adopt → 500            （不是"已经处理过"）
同名沉淀两次                    技能文件保留老正文 + 追加 `## 归档` 一段
把候选状态重置成 pending 再点    仍 200，`## 归档` 只出现 1 次（幂等）
```

测试：`cargo test` 985 passed / 0 failed / 3 ignored（盘符用例修好后，之前那条环境性失败也消失了）。

---

## 20. 实施记录 · 像你（P4.5，2026-11-15 夜）

P4 把"经验"接成闭环之后，还差最后一层：那些经验里有一类不是"做法"，而是**你的规矩**
（先给结论、交付给文件名、别铺背景）。这类东西写进技能或记忆都不对——技能是动作，记忆要续接才带出，
而规矩必须**每轮都生效**。它该在卡里。

### 20.1 三件事

| 事 | 做法 |
|---|---|
| 口径能被提炼 | 复盘新增第五类 `type="rule"`（判断型）；候选表 kind 增加 `rule`；采纳 = 追加进这个 Agent 的卡 |
| 卡里能放你的话 | 约定两个小节：`## 我的口径`（规矩）与 `## 我说话的样子`（语料）。**标题固定**——写法自由就统计不出来，「像你几分」也就无从谈起 |
| 像你几分 | `GET /api/growth/profile`：采纳按类型计数、卡里口径/语料/字数、归你的记忆、技能开关数、最近一轮前缀占比 |

### 20.2 三条边界（都写进了代码）

1. **只写进已存在的卡**：`Agent` 不存在就报错，不凭空建一张空壳卡。
2. **先算后写、幂等**：先在内存里算出新卡；这句已在卡里就返回「（已在）」，**不存档、不落盘**——
   否则连点两次会在修订史里留两条一模一样的记录（第一版实现就是这么错的，验收时发现的）。
3. **写前存档**：卡上限 800 字，`save()` 会拒绝超长；失败时磁盘上还是旧卡，修订史里那一笔对应真实改动。

### 20.3 「像你几分」为什么不给总分

四个实数各自说话：**已采纳经验数、卡里的口径条数、归你的记忆条数、最近一轮前缀占上下文的百分比**。
合成一个 0–100 的分数很容易，但它回答不了"我该干什么才能更像"——而四个数各自都知道下一步该补哪一块。

### 20.4 验收（真跑）

```
采纳 2 条口径 → data/agents/real/AGENT.md 出现 `## 我的口径` 与两行；第二轮插在同一节下
同一句再采纳   → adopted_ref 带「（已在）」，卡文件 md5 不变，修订史仍 1 版
GET profile    → adopted {rule:1}, agents[0].rules=1, prefix {bytes:14000, total:35500, share:39.4%}
```

测试：`cargo test` 990 passed / 0 failed / 3 ignored；`typecheck`、`build`、UI guard 全绿。
**界面截图这次没拿到**：本机无头 Edge 突然不产图（`--dump-dom about:blank` 也无输出），
不是页面问题——前端已确认新文案进包（`你的成分`/`口径` 在构建产物里），接口与数据均已真跑。
