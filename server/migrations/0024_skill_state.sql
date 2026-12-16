-- 技能状态（P3）：安装来源 + 启停。
--
-- 为什么状态进库、正文留在文件：技能正文是人会改的（也会被模型沉淀改写），
-- 而"装没装过、从哪装的、校验和是多少、开没开"是**事实记录**，要能查、要能回滚判断。
-- 放进文件里会跟正文混在一起，改一次正文就丢一次来源。

CREATE TABLE IF NOT EXISTS skill_state (
    name         TEXT PRIMARY KEY,
    version      TEXT NOT NULL DEFAULT '',
    sha256       TEXT NOT NULL DEFAULT '',
    source       TEXT NOT NULL DEFAULT '',   -- 安装来源（url 或本地路径），空 = 手工创建
    enabled      INTEGER NOT NULL DEFAULT 1,
    installed_at TEXT NOT NULL
);
