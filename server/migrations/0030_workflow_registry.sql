-- 工作流卡注册表（0030）：校验状态 + 使用时间 + 离线整理审计。
--   status: qualified（校验通过，可注入）| quarantined（未通过，隔离不注入）| retired（重复/过时淘汰）。
--   经验（迁移 / 兼容）：加列给默认值（旧数据默认 qualified、保持原行为）；索引按查询条件建。
ALTER TABLE turn_workflows ADD COLUMN status TEXT NOT NULL DEFAULT 'qualified';
ALTER TABLE turn_workflows ADD COLUMN qualify_note TEXT NOT NULL DEFAULT '';
ALTER TABLE turn_workflows ADD COLUMN qualified_at TEXT;
ALTER TABLE turn_workflows ADD COLUMN last_used_at TEXT;

CREATE INDEX IF NOT EXISTS idx_turn_workflows_status ON turn_workflows(status);

CREATE TABLE IF NOT EXISTS memory_consolidations (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    ran_at      TEXT NOT NULL,
    trigger_src TEXT NOT NULL DEFAULT 'auto',
    stats_json  TEXT NOT NULL DEFAULT '{}'
);
