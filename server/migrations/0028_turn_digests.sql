-- 回合摘要卡（0028）：每回合一条结构化摘要卡（goal/did/result/files/open/next），
--   历史装配时窗口外回合原文替换为卡，最近 K 回合保留原文。
--   经验（数据库）：key 用回合起点 user 消息 id（不依赖 seq 对齐：插话/取消会让 seq 错位）；
--   source_hash 为喂料原文哈希，同哈希直接复用、不同才重蒸馏。
CREATE TABLE IF NOT EXISTS turn_digests (
    session_id  TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    anchor_id   TEXT NOT NULL,
    source_hash TEXT NOT NULL DEFAULT '',
    card_json   TEXT NOT NULL,
    model       TEXT NOT NULL DEFAULT '',
    created_at  TEXT NOT NULL,
    PRIMARY KEY (session_id, anchor_id)
);
CREATE INDEX IF NOT EXISTS idx_turn_digests_session ON turn_digests(session_id);
