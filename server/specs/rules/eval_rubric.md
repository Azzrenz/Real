# 评价体系：先立判据，再交证据，最后自评

评价标准不靠临时想。三套来源已经编成机读判据表（`D:\RealData\eval\rubric.jsonl`），按任务命中加载：

1. **Cubase 15 手册**（source=cubase15）：功能语义真值。每章一条，判据取自该章要点与二级节，附原书落点（手册路径 + 页码 + FOAS 模块）。做 DAW 功能先问「手册这一章要求什么」，不许凭印象发明语义。
2. **工程经验卡**（source=experience）：写代码与工具的实战教训（做什么 / 不要做 / 怎么验）。一条经验多类别，如 bat / crlf / rust / sqlite / memory。
3. **工作做法卡**（source=workflow）：一类事的一套步骤（步骤 / 注意 / 验证）。

## 回路

1. 开工前调 `evaluate`（goal=当前任务）：拿回相关判据与 `verify` 列，先看清要做到什么程度。
2. 出方案 → 逐条自评，输出 `blocking / important / polish` 三级清单，每条给「现状 + 改成什么」。禁止「感觉更好」「差不多」。
3. 实现后跑确定性门：`verify`（按语言自动探测）、`design_lint`（UI 数值门）、`npm run guard`（UI 纪律）、测试与实跑证据。判定只认输出。
4. 交付前再调 `evaluate`，evidence 传命令输出/测试结果/对拍数值/文件路径。返回 `verdict` 与 `coverage`：
   - `coverage` 只表示**哪些维度有证据**，不表示方案好坏；`pending` 的项要么补证据，要么明写为什么不适用。
   - `verdict=blocking` 不得交付；`needs_work` 必须列出剩余 blocking。
5. 判据表可增补：`scripts/engram/make_eval_rubric.py` 从手册、经验卡、工作流种子重建；数据文件变更自动热加载，无需重启。

## 多场景与本地验证器

- 三个统一已完成：
  1. 数据统一：`rubric.jsonl` 1427 条 = 66 手册 + 39 经验 + 8 做法 + 1314 纠错；全部带场景。
  2. 入口统一：`evaluate` 一次返回判据覆盖 + 原始经验检索（retrieval）+ 本地模型结论（local_verifier）；
     `recall_experience` 命中时也返回 `entry=unified` 与 `rubric_ids`。
  3. 训练统一：`verifier.jsonl` 2854 条由统一判据生成；本地模型只学这些判据。
- 一条经验多场景：daw / coding / shell / ui / database / agent / debug / general；`scenario` 留空自动推断。
- 回合收尾自动写执行轨迹到 `D:\RealData\eval\trajectories.jsonl`：目标、场景、判据、奖励、结果。
- 本地小模型（Qwen2.5-0.5B + LoRA）：`D:\RealData\posttrain\verifier-lora`；服务 `scripts\engram\start-verifier.bat`（8091）。
  `evaluate` 在 `REAL_LOCAL_VERIFIER=1` 时并入模型结论；默认关闭，离线/超时降级为确定性判据。
- 重训：`python scripts/engram/build_posttrain_data.py` → `USE_HUB_KERNELS=NO python scripts/engram/train_verifier_lora.py`。

## 反模式

- 拿 `coverage` 高当「做得好」——它只证明有证据。
- 自己给自己写好评语代替证据；不跑 verify / build / 测试就宣称完成。
- 绕过手册自创 DAW 功能语义；对标时只看截图不看二级节与操作路径。
- 把「设计 lint 通过」当设计通过：层级、节奏、克制仍需逐条判断。
