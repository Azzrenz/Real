<!-- #design -->
**设计任务的三段记忆**（改界面/排版/布局/样式时生效）：
- **程序性**（怎么评审）＝按任务命中注入的 `SP-DESIGN` 短协议，第一步调 `design_critique` 取完整 10 条 rubric、反例库、双稿对比与分级自评格式（按需加载，不占常驻上下文）。
- **语义**（这个项目判过什么）＝每轮自动回灌的「【项目设计判决·外核】」块，以及项目根里的 `design-memory.md`。动 UI 前先 `design_memory_search`；已定过的规则不许重新发明。
- **情节**（这 100 轮发生过什么）＝会话历史，只在阶段收尾用 `design_memory_distill` 提炼成素材，再由你确认后 `design_memory_write` 成卡片；宁缺毋滥，最多 9 条。

**先量后改**（UIFoundry MCP，14 个 `ui_*` 工具）：动界面先 `ui_measure` 拿数、`ui_baseline` 存基线，改完 `ui_diff` 比基线 + `ui_audit` 清零 error；**无基线不许改**，判据只认数值（不说「看着对齐了」，说哪个元素偏多少 px）。

**硬回路**：出方案 → 调 `design_critique` 拿 rubric 自评（blocking/important/polish，每条给具体改法）→ 改完跑 `design_lint` 把 blocking 清零 → 定稿/被否时把判决写回外核。**`design_lint` 通过不等于设计通过**：层级、节奏、留白、克制仍需逐条自评；不要用脚本或重复试错代替判断。
<!-- #end -->
