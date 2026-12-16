-- 养成层的候选账：复盘产出的「可复用经验」先落这里，等人点头才进技能库/记忆。
--
-- 为什么必须落盘（P4）：
--   · 之前候选只作为一条 SSE 事件飘过去，刷新即失——用户离线时产出的经验直接蒸发；
--   · 「采纳/忽略」需要状态，否则同一轮复盘每次都会再建议一遍，越用越吵；
--   · 采纳必须可追溯：谁的建议、凭什么（evidence）、什么时候被采纳、落到了哪个技能/记忆键。
--
-- 边界：本表**只记候选与决定**。技能正文仍写在 <skills>/<name>/SKILL.md，
-- 记忆仍写 memories 表——这里不复制正文，只留指纹（adopted_ref）。
CREATE TABLE IF NOT EXISTS evolution_candidates (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id  TEXT NOT NULL,                 -- 哪一轮复盘产出的
    agent_id    TEXT NOT NULL DEFAULT '',      -- 当时是谁在干（空 = 默认人格）
    kind        TEXT NOT NULL,                 -- skill | memory
    name        TEXT NOT NULL,                 -- 候选名（技能名 / 记忆键后缀）
    category    TEXT NOT NULL DEFAULT '',      -- 架构|UI|工程|排障|应用
    summary     TEXT NOT NULL,                 -- 一句话：这条经验是什么
    evidence    TEXT NOT NULL,                 -- 凭什么：来自哪个工具/哪句原话
    body        TEXT NOT NULL DEFAULT '',      -- 技能正文（kind=skill 时写进 SKILL.md）
    merge_into  TEXT NOT NULL DEFAULT '',      -- 并入已有技能（空 = 新建）
    status      TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','adopted','rejected')),
    created_at  TEXT NOT NULL,
    decided_at  TEXT NOT NULL DEFAULT '',
    adopted_ref TEXT NOT NULL DEFAULT ''        -- 采纳后落到哪：技能名 / 记忆键
);

-- 界面按「待定优先 + 新的在前」取；工作台只看 pending
CREATE INDEX IF NOT EXISTS idx_evo_status ON evolution_candidates(status, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_evo_session ON evolution_candidates(session_id, created_at DESC);
CREATE UNIQUE INDEX IF NOT EXISTS uq_evo_open_name
    ON evolution_candidates(kind, name)
    WHERE status IN ('pending', 'adopted');
