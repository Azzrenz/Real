-- 工作流经验卡（0029）：每轮真实执行过程 → 可复用的「这类事怎么做」流程卡。
--   session_id = '' 表示全局卡（source=workbuddy：WorkBuddy 侧沉淀，如「从零搭建 DAW 项目」的做法）。
--   自动卡 source=auto，anchor_id = 回合起点 user 消息 id（与 turn_digests 同键）。
--   card_json: {name, when[], steps[], watch[], verify[], evidence}
CREATE TABLE IF NOT EXISTS turn_workflows (
    session_id  TEXT NOT NULL DEFAULT '',
    anchor_id   TEXT NOT NULL,
    name        TEXT NOT NULL DEFAULT '',
    card_json   TEXT NOT NULL,
    source      TEXT NOT NULL DEFAULT 'auto',
    model       TEXT NOT NULL DEFAULT '',
    source_hash TEXT NOT NULL DEFAULT '',
    hits        INTEGER NOT NULL DEFAULT 0,
    created_at  TEXT NOT NULL,
    PRIMARY KEY (session_id, anchor_id)
);
CREATE INDEX IF NOT EXISTS idx_turn_workflows_name ON turn_workflows(name);
