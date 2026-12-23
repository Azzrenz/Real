-- 工具记忆（0031）：反复使用的脚本 / 命令 / 工具用法累计（tool_usage），
--   sessions 为出现过的不同会话数（tool_usage_sessions 去重）；promoted=1 时 artifact 指向 scripts/ 下落盘脚本。
--   经验（迁移）：累计表以 (tool, sig) 为主键幂等 upsert；会话去重单独一张小表，避免重复计数。
CREATE TABLE IF NOT EXISTS tool_usage (
    tool         TEXT NOT NULL,
    sig          TEXT NOT NULL,
    label        TEXT NOT NULL DEFAULT '',
    body_json    TEXT NOT NULL DEFAULT '{}',
    uses         INTEGER NOT NULL DEFAULT 0,
    sessions     INTEGER NOT NULL DEFAULT 0,
    promoted     INTEGER NOT NULL DEFAULT 0,
    artifact     TEXT NOT NULL DEFAULT '',
    note         TEXT NOT NULL DEFAULT '',
    created_at   TEXT NOT NULL,
    last_used_at TEXT,
    PRIMARY KEY (tool, sig)
);
CREATE INDEX IF NOT EXISTS idx_tool_usage_promoted ON tool_usage(promoted, uses DESC);

CREATE TABLE IF NOT EXISTS tool_usage_sessions (
    tool       TEXT NOT NULL,
    sig        TEXT NOT NULL,
    session_id TEXT NOT NULL,
    PRIMARY KEY (tool, sig, session_id)
);
