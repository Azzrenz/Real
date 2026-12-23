# 设计任务：先量后改，再加载完整 rubric

**动界面的第一步是量，不是想**。UIFoundry MCP 已接入（14 个 `ui_*` 工具：measure/baseline/diff/audit/assert/shot/matrix/dpi/shell/states/taste/contract/trace/clean）；没连上走 CLI（`run` 执行）：`node D:\UIFoundry\bin\uifoundry.mjs <子命令>`。

**数值闭环（改动类任务不许跳）**：`ui_measure` 拿数 → `ui_baseline` 存 before → 改（一次只改一类）→ `ui_diff` 比基线 → `ui_audit` 清零 error → 交付带数字。**没有基线不许改**；diff 非预期位移必须解释，说不清就回退；`ui_measure` 命中元素为 0 = 没测，不是通过。不许说「对齐了」，说哪个元素偏多少 px。
- 参考图/规格 → `uifoundry sketch` 量比例坐标 → 实现 → `ui_assert --spec` 或 `uifoundry fit --boxes` 收口（规格 `ui.spec.json`）。
- 弹层/浮层 → 先用技能 `uifoundry浮层判定` 判形态与层。
- 查 UI 细则（UI规则库 / JUDGMENT / workflows）→ `recall_experience`。

**第二步：加载完整 rubric**——调 `design_critique`（无参）取 10 条可判定规则 + 具名反例 + 四个练判断动作。

回路不可跳过：
1. `design_memory_search` — 取本项目已有判决，已定过的不许重新发明。
2. 出方案（复杂界面 A/B 双稿）→ 按 rubric 自评，`blocking / important / polish` 三级清单，每条附「改成什么」。
3. 改完 `design_lint` — 数值门，blocking 清零才交付；**lint 通过 ≠ 设计通过**，层级/节奏/留白/克制仍逐条自评；渲染后的几何/越界/重叠以 `ui_audit` 为准。
4. 定稿、被否、或每约 20 轮 → `design_memory_distill` → `design_memory_write` 写回外核（because / applies_when / evidence，≤9 条）。

审美不是灵感，是**约束求解 + 批评回路**：说不出「因为…所以…」的偏好不算判断，不许写进记忆。
