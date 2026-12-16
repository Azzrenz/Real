-- 成本与用量落库。
--
-- 为什么要落库：`CostTracker` 只活在内存 + SSE 里，界面刷新一次账就没了。
-- 工作台层的「账本」卡片与「按 Agent 花费」没有历史可画，等于仪表盘建在空气上。
--
-- 口径：逐笔入账、事后不重算（与 cost.rs 一致）——这里存的是**当时**按当时模型与峰谷倍率
-- 算出来的那一笔，不是拿今天的价目表回头重算的估值。
ALTER TABLE turn_logs ADD COLUMN cost_yuan     REAL    NOT NULL DEFAULT 0;
ALTER TABLE turn_logs ADD COLUMN input_tokens  INTEGER NOT NULL DEFAULT 0;
ALTER TABLE turn_logs ADD COLUMN output_tokens INTEGER NOT NULL DEFAULT 0;
ALTER TABLE turn_logs ADD COLUMN cached_tokens INTEGER NOT NULL DEFAULT 0;
ALTER TABLE turn_logs ADD COLUMN agent_id      TEXT    NOT NULL DEFAULT '';
ALTER TABLE turn_logs ADD COLUMN model         TEXT    NOT NULL DEFAULT '';

-- 账本按时间窗与按 Agent 两个切面查询，各给一条索引（不做全表扫）。
CREATE INDEX IF NOT EXISTS idx_turn_logs_created ON turn_logs(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_turn_logs_agent   ON turn_logs(agent_id, created_at DESC);
