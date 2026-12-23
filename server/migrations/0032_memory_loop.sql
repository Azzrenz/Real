-- 记忆闭环（0032）：结果归因计数 + 阶段摘要（turn_chapters）。
--   归因：卡/工具被注入后按本轮成功/失败回写 used_ok / used_fail（好加权、坏降权/隔离）。
--   阶段卡：相邻回合摘要合并为一张（covers_json 记录覆盖的 anchor 列表）。
--   经验（迁移 / 幂等）：只加列带默认值与新增表，不重建旧表；覆盖列表存 JSON，读侧按 anchor 映射不依赖顺序。
ALTER TABLE turn_workflows ADD COLUMN used_ok INTEGER NOT NULL DEFAULT 0;
ALTER TABLE turn_workflows ADD COLUMN used_fail INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tool_usage ADD COLUMN used_ok INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tool_usage ADD COLUMN used_fail INTEGER NOT NULL DEFAULT 0;

-- 二级摘要（阶段卡）：把相邻的回合摘要卡合并成阶段摘要（chapter card），历史装配时旧回合按章压成一张。
CREATE TABLE IF NOT EXISTS turn_chapters (
    session_id  TEXT NOT NULL,
    chapter_id  TEXT NOT NULL,
    covers_json TEXT NOT NULL DEFAULT '[]',
    card_json   TEXT NOT NULL,
    source_hash TEXT NOT NULL DEFAULT '',
    model       TEXT NOT NULL DEFAULT '',
    created_at  TEXT NOT NULL,
    PRIMARY KEY (session_id, chapter_id)
);
CREATE INDEX IF NOT EXISTS idx_turn_chapters_session ON turn_chapters(session_id);
