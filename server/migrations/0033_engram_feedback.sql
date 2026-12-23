-- 经验卡结果归因：被注入的经验卡按回合结果累计成功/失败，用于打分加权与低质卡隔离。
CREATE TABLE IF NOT EXISTS engram_feedback (
    card_id TEXT PRIMARY KEY,
    ok INTEGER NOT NULL DEFAULT 0,
    fail INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL DEFAULT ''
);
