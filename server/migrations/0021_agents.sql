-- Agent 身份层：一个 Agent = 一张卡 + 一个名字 + 一个私有记忆域。
--
-- 真相源是 <data>/agents/<id>/AGENT.md（可手改、可进 git），本表只是索引与开关。
-- 卡被手改后 card_hash 与本表不一致 → 读卡时以文件为准并回写索引（文件优先，DB 不冒充真相）。
--
-- 为什么单独一张表，而不是复用 settings：
--   settings 是「全局一份」的键值袋，多 Agent 需要的是「一行一个身份」，
--   混进去就得在值里塞 JSON 数组，查询、约束、并发全都退化成字符串处理。
CREATE TABLE IF NOT EXISTS agents (
    id             TEXT PRIMARY KEY,            -- slug（小写英文/连字符），同时是目录名
    name           TEXT NOT NULL,               -- 人读名字
    role           TEXT NOT NULL DEFAULT '',    -- 一句话职责
    avatar         TEXT NOT NULL DEFAULT '',    -- emoji 或文件名
    model          TEXT NOT NULL DEFAULT '',    -- 空 = 跟随全局设置
    enabled        INTEGER NOT NULL DEFAULT 1,
    card_hash      TEXT NOT NULL DEFAULT '',    -- AGENT.md 的 fnv 摘要（判「卡已手改」）
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL,
    last_active_at TEXT NOT NULL DEFAULT ''
);

-- 房间参与者：一条会话 = 一个房间；solo 房间只有一行。
-- P0 只写 solo 的那一行，P2 才有多行——先把表建好，免得届时要改已有数据。
CREATE TABLE IF NOT EXISTS session_agents (
    session_id TEXT NOT NULL,
    agent_id   TEXT NOT NULL,
    joined_at  TEXT NOT NULL,
    PRIMARY KEY (session_id, agent_id)
);

-- 会话侧三列。三个字段回答三个不同的问题，不许合并：
--   agent_id = 谁在干（solo 房的主 Agent；空 = 默认人格）
--   kind     = 几个人干（solo | room），决定装配路径
--   board    = 这件事处在哪一栏（todo/doing/done/blocked/archive），由人拖
-- board 与 status 必须分开：status 是运行时写的「在不在跑」，拖到 done 不能被当成任务结束。
ALTER TABLE sessions ADD COLUMN agent_id TEXT NOT NULL DEFAULT '';
ALTER TABLE sessions ADD COLUMN kind     TEXT NOT NULL DEFAULT 'solo';
ALTER TABLE sessions ADD COLUMN board    TEXT NOT NULL DEFAULT 'todo';

CREATE INDEX IF NOT EXISTS idx_sessions_board ON sessions(board, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_session_agents_agent ON session_agents(agent_id);
