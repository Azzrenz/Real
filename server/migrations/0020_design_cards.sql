-- 设计记忆「外核」：项目级设计判决（语义记忆）的独立存储。
-- 与 memories 表分开的原因：memories 是自由文本回灌管道（结论/对话/错误），
-- 设计判决是**结构化卡片**，要能被检索、被引用计数、被新证据覆盖、被降级为历史。
-- 两者生命周期不同，混在一张表里迟早互相污染。

CREATE TABLE IF NOT EXISTS design_cards (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    workspace       TEXT NOT NULL,               -- 项目根（作用域隔离）
    key             TEXT NOT NULL,               -- 稳定键：slug-fnv8；同键 upsert = 覆盖
    rule            TEXT NOT NULL,               -- 判决：一句可执行的话，≤200 字
    because         TEXT NOT NULL,               -- 为什么（设计目标 / 用户反馈 / 数据）
    applies_when    TEXT NOT NULL,               -- 适用条件（防止被乱套用到别的场景）
    counter_example TEXT NOT NULL DEFAULT '',   -- 反例：什么时候不该这么做
    evidence        TEXT NOT NULL,               -- 证据：文件:行 / 轮次 / 用户原话片段
    status          TEXT NOT NULL DEFAULT 'active', -- active | superseded | stale
    hits            INTEGER NOT NULL DEFAULT 0,  -- 被检索/注入命中次数（卫生判定用）
    session_id      TEXT NOT NULL DEFAULT '',
    history         TEXT NOT NULL DEFAULT '',    -- 被覆盖的旧判决（纯文本留痕，不依赖 JSON1）
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL,
    UNIQUE(workspace, key)
);
CREATE INDEX IF NOT EXISTS idx_design_cards_ws_status
    ON design_cards(workspace, status, hits DESC, updated_at DESC);
