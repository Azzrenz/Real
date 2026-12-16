-- 房间发言账：谁说了、为什么轮到它、这一句花了多少。
--
-- 为什么单独一张表而不是复用 turn_logs：turn_logs 是"一轮任务的账"（按 seq 排、带结论摘要），
-- 房间账是"一句话的账"（按发言顺序排、带发言理由）。两者的主键语义不同，
-- 混在一张表里，之后想按"谁被 @ 了"或"谁总在收尾"做统计就得靠猜字段。
--
-- 用途有两个，都很具体：
--   ① 预算闸门：今天的房间花费 = 本表按日求和（不需要去翻 turn_logs 再减）；
--   ② 公平性：连续几轮都是同一个人先开口，说明轮转没生效 —— 这件事只有账能发现。
CREATE TABLE IF NOT EXISTS room_turns (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id  TEXT NOT NULL,
    agent_id    TEXT NOT NULL,               -- 空 = 默认人格
    round       INTEGER NOT NULL,            -- 本条用户消息内的第几次发言（0 起）
    reason      TEXT NOT NULL,               -- mention | assigned | rotation | solo
    cost_yuan   REAL NOT NULL DEFAULT 0,
    created_at  TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_room_turns_sess ON room_turns(session_id, id);
CREATE INDEX IF NOT EXISTS idx_room_turns_created ON room_turns(created_at);
