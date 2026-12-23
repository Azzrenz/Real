# ADR 0002 · 读写分离上下文：回合摘要卡（CED 式）

- 状态：**已采纳**（P0）
- 日期：2026-12-18
- 影响面：`server/migrations/0028_turn_digests.sql`、`server/src/agent/memory/turn_digest.rs`、
  `server/src/agent/history/mod.rs`、`server/src/agent/orchestration/workflow.rs`、`server/src/db/repos.rs`

## 背景

参照 DeepSeek V4.1-Flash 的 CED（因果编码器-解码器）思路：40 层拆成
前 20 层「读」（encoder，激活 8B，把长上下文压成全局摘要）与后 20 层「写」
（decoder，激活 16B，直接复用第 20 层产物、不再重读原文）；配套
SWA 有界回放（最近窗口保精确原文）与 CSA2 跨层复用（Full / Reindex / Reuse 三态）。

Real 现状（反面对照）：

- `decide()` 每轮把 `instructions + tools + items（全 history）` 整包发出——每个工具轮都
  **全量重读**（活跃会话实测 100K–150K token）；
- 跨回合压缩只有「模板拼接」（`archive.rs::archive_old_body` 用 turn_logs 的
  诉求/结论/文件拼摘要），且被 `may_rewrite` 闸门锁住（热缓存 1800s 内不动）；
- `cheap_model` 设施已存在（标题/进化用），主循环读上下文**没用**。

## 决策

把「读上下文」与「写决策」在**应用层**拆开（模型内部改不了，改架构）：

| CED | Real 对等物 |
|---|---|
| 前 20 层「读」（便宜、产摘要） | **读侧蒸馏**：回合结束后台调用 `cheap_model`（`cheap_model_of` / `catalog.cheap_model`），把本轮原文压成结构化 `DigestCard{goal,did,result,files,open,next}`，落 `turn_digests`（key = 回合起点 user 消息 id） |
| L20 交出全局 KV | 摘要卡落库 + 原文包落盘（`spill_dir/turn-<anchor>.json`，路径固定不走时间戳） |
| 后 20 层「写」（复用摘要） | `build_history` 装配时：窗口外回合 → 摘要卡（一条 user 消息，带原文包指针）；主模型不再读到旧回合原文 |
| SWA 有界回放 | 最近 `keep_turns` 回合保留原文（`REAL_DIGEST_KEEP_TURNS`，默认 2） |
| CSA2 三态（Full/Reindex/Reuse） | `turn_digests.source_hash` = 喂料 FNV-1a：无卡=**Full**；同锚点哈希变=**Reindex**；哈希同=**Reuse**（零调用，装配期只读卡） |
| 分层索引 | 摘要卡只给「原文包」指针，模型按需 `read` 回取 |

## 关键约束（确定性归后端）

1. **时机沿用改写闸门 `may_rewrite`**（冷缓存或越发送安全线）：热缓存下的历史改写会击穿前缀缓存，
   这是既有纪律（见 `history/mod.rs`、`govern.rs` 注释）。`REAL_DIGEST_ALWAYS=1` 可按需放开为
   「每轮滚窗」（有界小窗口换每轮一次有界 miss，延迟降、命中率降，按实测定取舍）。
2. **卡文本逐字节稳定**：原文包路径按 anchor 固定（无时间戳）→ 同一会话重复装配逐字节一致（幂等），
   不因多次重建把前缀打散。已有单测钉住。
3. **摘要化与 `archive_old_body` 互斥**：`digested_turns > 0` 时让位（两套摘要叠加会错位，
   旧模板按 turn_logs seq 对齐）。
4. **配平不破坏**：`items` / `item_ids` / `item_orig` 三个平行数组同步 splice，`persist_rewrites` 照常。
5. **安全降级**：无卡的回合保持原文；蒸馏失败用确定性兜底卡（诉求=用户首句/结论=末条助手回复）；
   任何失败不影响主流程（`on_turn_end` 后台 spawn，错误只记日志）。

## 代价（必须承认）

- 每回合多一次便宜模型调用（≤600 输出 token，`reasoning_effort(none)`）；默认有 `REAL_TURN_DIGEST=0` 可关。
- 闸门放行时窗口外回合的首轮替换是一次前缀改写（与既有 archive 同级代价）。
- 摘要卡可能漏信息 → 兜底是原文包指针（`read` 回取），不是靠记忆。

## 实测方法

```bash
# 压缩事件（有 savings 才记）
sqlite3 D:\RealData\db\real.db "select kind, datetime(created_at), substr(payload_json,1,120) from events where kind='ctx.rewrite' and payload_json like '%turn_digest%' order by id desc limit 5;"
# 摘要卡
sqlite3 D:\RealData\db\real.db "select session_id, anchor_id, model, substr(card_json,1,120) from turn_digests order by created_at desc limit 5;"
# 压前/压后 input_tokens（llm.usage）
sqlite3 D:\RealData\db\real.db "select id, json_extract(payload_json,'$.input'), json_extract(payload_json,'$.cached'), json_extract(payload_json,'$.output') from events where session_id='<SID>' and kind='llm.usage' order by id desc limit 10;"
```

判据：同会话 ≥4 回合后在「冷/越线」时刻各轮 `input` 显著下降、`cached` 命中率不塌，
且答案质量不退化（摘要卡含诉求/结论/文件/未决 + 原文包指针）。

## 环境变量

- `REAL_TURN_DIGEST=0`：关闭读侧蒸馏 + 回合摘要化
- `REAL_DIGEST_KEEP_TURNS`：保留原文的最近回合数（默认 2）
- `REAL_DIGEST_MATERIAL_CHARS`：蒸馏喂料上限（默认 8000 字符）
- `REAL_DIGEST_ALWAYS=1`：无视改写闸门每轮滚窗（默认关）
- `REAL_ENCODER_MODEL`：显式指定读侧蒸馏模型（默认取档案 cheap_model）

## 回退方案

`REAL_TURN_DIGEST=0` 即完全回到 ADR 0001 时期的全量历史行为（迁移/表留着无害）。
