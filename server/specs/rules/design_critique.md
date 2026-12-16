# 设计任务：先加载完整 rubric，再动手

**第一步必须调 `design_critique`**（无参）取完整评审清单：10 条可判定规则 + 命名为反模式 + 四个练判断的动作 + 交付回路。它不占常驻上下文，命中设计任务时按需展开。

回路不可跳过：
1. `design_memory_search` — 取本项目已有判决，已定过的不许重新发明。
2. 出方案（复杂界面做 A/B 双稿对比）→ 按 rubric 自评，输出 `blocking / important / polish` 三级清单，每条附「改成什么」。
3. 改完 `design_lint` — 数值门，blocking 清零才能交付；**lint 通过 ≠ 设计通过**，层级/节奏/留白/克制仍逐条自评。
4. 定稿、被否、或每约 20 轮 → `design_memory_distill` → 真判决用 `design_memory_write` 写回外核（带 because / applies_when / evidence，最多 9 条，宁缺毋滥）。

审美不是灵感，是**约束求解 + 批评回路**：说不出「因为…所以…」的偏好不算判断，不许写进记忆。
