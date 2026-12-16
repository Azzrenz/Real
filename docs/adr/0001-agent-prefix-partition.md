# ADR 0001 · Agent 卡在前缀中的位置（前缀缓存分区）

- 状态：**已采纳**（P0）
- 日期：2026-11-14
- 影响面：`agent/context.rs`、`agent/persona/`、`agent/orchestration/workflow.rs`
- 关联：《AI 工作台-赛博自己-开发方案》§7.1

## 背景

引入 Agent 身份层后，每个 Agent 有自己的名字、职责、边界与口吻（一张 `AGENT.md` 卡）。
原段序把 `persona` 放在**第一段**：

```
persona → output_discipline → narration → journal → design → answer
```

前缀缓存按**字节前缀匹配**。变量放在第一段，等于换 Agent 时整段前缀全部未命中。
按 CONTRIBUTING §六的判据（命中价约为未命中的 1/50），这不是"稍微贵一点"，是每换一次 Agent
就把 6k+ token 按未命中价重算一遍。

## 决策

段序一次性改为：

```
① 共用纪律块   output_discipline → narration → journal → design      ← 所有 Agent 逐字节相同
② Agent 卡块   AGENT.md 的 #card 正文（≤800 字）                      ← 唯一变量
③ 收尾块       answer（最终回复格式）                                 ← 保持近因位置
```

三条理由：

1. **变量后移**：换 Agent 只 miss ①②之间的边界之后的部分（约 1–2k token），而非整段。
2. **answer 仍在最末**：它原本就为"收尾那一刻的近因窗口"放在最后，这一意图不能被牺牲。
3. **共用块逐字节相同**：只要不碰 `prompts/workflow/*.md`，所有 Agent 共享同一份缓存。

`CONVERGENT_SYSTEM_PROMPT` 保留为「默认卡」的编译产物（无 Agent 的会话走它），
对外行为不变；有 Agent 的会话走 `system_prefix(card)`。

## 代价（必须承认）

- 默认会话的 persona 也**从第一段挪到了第二段**。这是一次性重排，之后永久固定。
- 段序改变意味着**历史会话的前缀缓存全部作废一次**。只发生一次，越早越便宜。

## 实测方法（未跑，需真 Key）

本机 `server/.env` 里的 Key 长度不足，无法跑真实计费，故本次只落了**可测的装置**，不落结论：

```bash
# 同一句话，同一会话，连发两轮，看第二轮 cache_hit 的绝对 token
curl -sN -X POST localhost:8943/api/sessions/$SID/chat \
  -H 'content-type: application/json' -d '{"message":"列出当前目录的文件"}' | grep -o '"cache_hit[^,]*'
```

判据：**第二轮 `cached` token 数 ≈ 第一轮 `input` token 数 − 变量段**。
若换 Agent 后 `cached` 掉到接近 0，说明服务端缓存粒度不支持中途分桶 —— 那再多分段也没用。

## 回退方案

若实测证明分段无收益（`cached` 在换 Agent 后仍然归零），则：

- Agent 卡追加在 `answer` 之后（最末），接受"跨 Agent 不共享缓存"；
- 把协作层参与者上限从 5 压到 3（见方案 §7.2 的预算闸门）。

回退只改 `context.rs::system_prefix` 一个函数，调用方不动。

## 铁律重申

本 ADR 定下的段序**永不重排**（CONTRIBUTING §六 第二条）。
将来要加新段，只能追加在 ③ 之后，不得插进 ① 中间。

---

## 实测结果（2026-11-14，真实 Key，DeepSeek 直连）

四组请求，`input` / `cached` 均为服务端返回的真实 token：

| 场景 | input | cached | 说明 |
|---|---|---|---|
| 甲人格 · 会话 1 · 第 1 轮 | 9716 | **0** | 首次请求，无缓存可命中 |
| 甲人格 · 会话 1 · 第 2 轮 | 11585 | **9600** | 同会话重复前缀，命中 99% |
| 乙人格 · 新会话 · 第 1 轮（改 `user` 前） | 9716 | **0** | 同前缀、换会话 → 完全不命中 |
| 乙人格 · 新会话 · 第 1 轮（改 `user` 后） | 9747 | **1280** | 命中 1280 = 共用纪律块的 token 数 |

### 结论一：卡块后移是对的，但只值 1280 token

跨 Agent 的共享命中量 = **1280 token**，正好等于「共用纪律块」的大小（卡块起点处即分叉）。
按 9716 的首次请求计，省下 13%；按峰谷价折算，每次"换人开新任务"省下的钱约等于
一次未命中计价的 1280 token。

### 结论二（推翻原假设）：跨会话缓存被 `user` 字段掐死了

原来的请求带 `.user(&self.session_id)`。DeepSeek 用 `user` 做缓存分区 ——
**每开一个新任务就是一个新的分区**，于是"同一份固定前缀"在第二个会话里必然全量未命中
（表中第三行 cached=0 就是它）。改成稳定值 `real-local`（`REAL_LLM_USER` 可覆盖）后，
才有了表中第四行的 1280。

这条比段序更致命：段序没改好只是"少省"，`user` 没改是"一点都不省"。
所以 `context.rs::cache_user()` 是这段设计的**前提**，不是优化。

### 结论三：工具面才是大头，且无法跨 Agent 共享

`tools_bytes = 21235`（约 7500 token），但它排在 instructions 之后。
卡块一分叉，工具面跟着全 miss —— 这是 wire 顺序决定的，代码层面改不了
（instructions 与 tools 是两个字段，无法交错）。
因此：**多开 Agent 这件事，真正的成本不是"卡写多长"，而是"每个 Agent 各自一份工具面"**。
这条直接影响协作层的参与者上限（方案 §7.2 默认 3 人，维持不变）。

### 验收口径（以后改装配必跑）

```bash
# 同一个会话连发两轮：第二轮 cached 应 ≥ 首轮 input 的 90%
# 新建一个不同 Agent 的会话发一轮：cached 应 ≈ 1280（共用块大小），不应为 0
```
