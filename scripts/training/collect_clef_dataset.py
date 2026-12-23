#!/usr/bin/env python3
"""CLEF 专属 LoRA 数据集 v0（首版聚焦子模块：顶栏接线 + 图标契约）。

数据来源（全部来自真实项目资料，不编造）：
1) real-behavior v1 的 sft_pairs 里 Clef + 顶栏/图标/契约相关轨迹对（任务 → 交付）
2) Clef git 历史中改 topbar.rs / icons/tools.rs / 图标契约 / 生成器的 commit → diff
3) clef-icons.contract.json ↔ svg_icons_data.rs 逐条 IconDef 生成对
4) 项目总纲里的固定流程（命令/验收）问答

输出：D:/RealData/datasets/clef-lora/v0/
  train.jsonl / eval.jsonl / eval_meta.json / stats.json / report.md
"""
from __future__ import annotations

import argparse
import collections
import glob
import hashlib
import json
import random
import re
import subprocess
from pathlib import Path

CLEF = Path(r"D:\Clef")
V1 = Path(r"D:\RealData\datasets\real-behavior\v1\sft_pairs")
OUT = Path(r"D:\RealData\datasets\clef-lora\v0")

BAD_PAT = re.compile(
    r"(<system-reminder|<user_query|<task-notification|\[SYSTEM NOTIFICATION|"
    r"额度已用尽|Tool .* not found|Model error retry|API Error|rate limit|"
    r"\[SECRET\]|\[图片数据|图片数据已省略|内容较长，已显示前|已截断 \d+ 字|"
    r"…\[|<!--|<\|)",
    re.I,
)
CLEF_CTX = re.compile(r"clef|clef-app|clef-cli|D:[\\/]Clef", re.I)
TOPIC_RE = re.compile(
    r"topbar|顶栏|hit_text|工具栏|图标|icon|i-brush|contract_id|clef-icons|"
    r"ICON-SPEC|gen_svg_icons|svg_icons_data|契约图标|图标契约|TextSlot|TextRect|TextValues",
    re.I,
)
STRONG_RE = re.compile(
    r"contract_id|i-brush|clef-icons|svg_icons_data|gen_svg_icons|ICON-SPEC|"
    r"契约图标|图标契约|hit_text|ui/topbar\.rs|TextSlot|TextRect|TextValues",
    re.I,
)


def split_eval(key: str, pct: int = 11) -> bool:
    """稳定划分：约 pct% 进评测集（同 key 永远同一侧）。"""
    h = int(hashlib.sha1(key.encode("utf-8")).hexdigest()[:8], 16)
    return h % 100 < pct


def clean(s: str) -> str:
    return (s or "").replace("\r\n", "\n").strip()


# ── 1) 轨迹对 ─────────────────────────────────────────────────────────────
def collect_trajectories() -> tuple[list[dict], dict]:
    files = sorted(glob.glob(str(V1 / "*.jsonl")))
    raw = 0
    seen: set[str] = set()
    rows: list[dict] = []
    stats = collections.Counter()
    for f in files:
        with open(f, encoding="utf-8") as fh:
            for line in fh:
                try:
                    o = json.loads(line)
                except Exception:
                    continue
                raw += 1
                p = clean(o.get("prompt"))
                r = clean(o.get("response"))
                if not p or not r:
                    continue
                blob = p + "\n" + r[:800]
                if not CLEF_CTX.search(blob):
                    stats["skip_not_clef"] += 1
                    continue
                if not TOPIC_RE.search(blob):
                    stats["skip_not_topic"] += 1
                    continue
                if BAD_PAT.search(p) or BAD_PAT.search(r):
                    stats["skip_bad_pat"] += 1
                    continue
                if len(p) < 12 or len(p) > 2400 or len(r) < 40 or len(r) > 3600:
                    stats["skip_len"] += 1
                    continue
                key = hashlib.sha1((p + "\x00" + r).encode("utf-8")).hexdigest()
                if key in seen:
                    stats["skip_dup"] += 1
                    continue
                seen.add(key)
                strong = bool(STRONG_RE.search(p + "\n" + r))
                has_code = "```" in r or r.count("\n    ") >= 2
                rows.append(
                    {
                        "id": f"traj:{key[:10]}",
                        "source": "ceil:traj" if False else o.get("source") or "traj",
                        "topic": "traj",
                        "prompt": p,
                        "response": r,
                        "meta": {"strong": strong, "has_code": has_code, "len": len(r)},
                    }
                )
                stats["kept"] += 1
    # 强相关优先：先按 (strong, has_code) 排序，再 hash 打散做训练集配比
    rows.sort(key=lambda x: (not x["meta"]["strong"], not x["meta"]["has_code"], -x["meta"]["len"]))
    train_pool = rows[: max(120, int(len(rows) * 0.85))]
    rest = rows[len(train_pool):]
    train, ev = [], []
    for x in rows:
        (ev if (split_eval(x["id"]) and len(ev) < 40) else train).append(x)
    train = train[:280]
    stats["selected_train"] = len(train)
    stats["selected_eval"] = len(ev)
    return train + ev, dict(stats)


# ── 2) git commit → diff ─────────────────────────────────────────────────
COMMIT_PATHS = [
    "crates/clef-app/src/ui/topbar.rs",
    "crates/clef-app/src/ui/icons/tools.rs",
    "crates/clef-app/src/ui/kit/svg_icons_data.rs",
    "assets/icons",
    "tools/gen_svg_icons.py",
]


def git(*args: str) -> str:
    r = subprocess.run(
        ["git", "-C", str(CLEF), *args],
        capture_output=True, text=True, encoding="utf-8", errors="replace",
    )
    return r.stdout if r.returncode == 0 else ""


def collect_commits() -> list[dict]:
    log = git("log", "--no-merges", "--format=%h\x1f%s\x1f%b\x1e", "--", *COMMIT_PATHS)
    rows: list[dict] = []
    for rec in log.split("\x1e"):
        rec = rec.strip("\n")
        if not rec.strip():
            continue
        parts = rec.split("\x1f")
        if len(parts) < 2:
            continue
        h, subj = parts[0].strip(), parts[1].strip()
        body = parts[2].strip() if len(parts) > 2 else ""
        diff = git("show", "--format=", "--no-color", h, "--", *COMMIT_PATHS)
        diff = clean(diff)
        if not diff or "diff --git" not in diff:
            continue
        # 只要 diff 里真有代码块（不是纯二进制/空）
        if not re.search(r"^[+-].*\S", diff, re.M):
            continue
        if len(diff) > 2200:
            diff = diff[:2200] + "\n…（diff 截断）"
        why = clean(body)[:500]
        prompt = (
            f"在 D:\\Clef（Rust + 自绘 UI 的 DAW）里完成这项改动：{subj}。"
            + (f"\n补充目标：{why}" if why else "")
            + "\n只给出实现改动（diff 或改动要点 + 代码），遵循现有图标契约与命名。"
        )
        rows.append(
            {
                "id": f"commit:{h}",
                "source": "git",
                "topic": "commit",
                "prompt": prompt,
                "response": diff,
                "meta": {"commit": h, "subject": subj},
            }
        )
    return rows


# ── 3) 契约图标 → IconDef 生成对 ─────────────────────────────────────────
def parse_icon_defs(text: str) -> dict[str, str]:
    """从 svg_icons_data.rs 切出每个 IconDef 块（id → 源文本）。"""
    out: dict[str, str] = {}
    lines = text.splitlines()
    i = 0
    while i < len(lines):
        if lines[i].strip() == "IconDef {":
            start = i
            j = i
            while j < len(lines) and lines[j].strip() != "},":
                j += 1
            if j >= len(lines):
                break
            block = "\n".join(lines[start : j + 1])
            m = re.search(r'id:\s*"([^"]+)"', block)
            if m:
                out[m.group(1)] = block
            i = j + 1
        else:
            i += 1
    return out


def collect_icons() -> tuple[list[dict], list[str]]:
    contract = json.loads((CLEF / "assets/icons/clef-icons.contract.json").read_text(encoding="utf-8"))
    items = contract["icons"]["list"]
    data_rs = (CLEF / "crates/clef-app/src/ui/kit/svg_icons_data.rs").read_text(encoding="utf-8")
    defs = parse_icon_defs(data_rs)
    rows: list[dict] = []
    ids = [x["id"] for x in items]
    for it in items:
        iid = it["id"]
        block = defs.get(iid)
        if not block:
            continue
        paths = [str(p.get("d", "")).strip() for p in it.get("paths", []) if p.get("d")]
        prompt = (
            f"在 Clef 的生成文件 crates/clef-app/src/ui/kit/svg_icons_data.rs 里，"
            f"为契约图标 `{iid}` 写出对应的 IconDef 条目（viewBox 16×16，"
            f"{len(paths)} 条 path，来自 assets/icons/clef-icons.contract.json）。"
            f"\n按现有生成格式原样给出这一条（含 PathDef 的 d/filled/stroked/sw 与 raw）。"
        )
        rows.append(
            {
                "id": f"icon:{iid}",
                "source": "contract",
                "topic": "icon",
                "prompt": prompt,
                "response": block,
                "meta": {"icon_id": iid, "paths": paths, "path_count": len(paths)},
            }
        )
    return rows, ids


# ── 4) 规则问答（来自 D:\Clef\.real\PROJECT.md 与 ICON-SPEC 的真实规定）─
KNOWLEDGE = [
    (
        "k:verify-flow",
        "在 Clef 改完 UI 源码后，怎么算做完、要跑什么命令？",
        "改完源码后必须 `cargo build -p clef-cli`（debug）并启动 Clef GUI 让用户亲眼验证，"
        "只停在量图/读代码/分析阶段不算完成。启动：`D:\\Clef\\target\\debug\\clef.exe gui \"D:\\Clef\\新工程 1\\新工程 1.clef\"`"
        "（环境变量 CLEF_ENGINE_MIXER=1、CLEF_ENGINE_TRACE=1，stderr 写 D:\\Clef\\logs\\live-debug.log）。"
        "验证 debug 版进程 Path、窗口 Responding，并出图确认界面。",
    ),
    (
        "k:ui-shot",
        "Clef 里要看界面/出图/图标评审，用什么命令？能不能用浏览器截图？",
        "一律用软件自带的离屏接口：`./target/debug/clef.exe ui shot <out.png> --view main --png`（无窗 WARP 渲染、不抢焦点，2560×1540）。"
        "局部放大用 PIL 从该图裁切。不截屏、不开 Chromium 截 HTML 页、不搭本地 HTTP 服务；HTML 只作指标数据表。",
    ),
    (
        "k:icon-pipeline",
        "Clef 新增一个顶栏契约图标的完整流程是什么？",
        "1) 在 `assets/icons/clef-icons.contract.json` 的 `icons.list` 追加条目（viewBox 16×16）"
        "→ 2) 在 `assets/icons/` 写 SVG 母版 → 3) `python tools/gen_svg_icons.py` 重新生成 "
        "`crates/clef-app/src/ui/kit/svg_icons_data.rs` → 4) 在 `crates/clef-app/src/ui/icons/tools.rs` "
        "把对应 Tool 的 `contract_id` 指向新 id，并删掉 `tool_icon_raw` 的手绘段。",
    ),
    (
        "k:icon-limit",
        "Clef 的契约图标为什么不能超过 40 图元？超了怎么办？",
        "`ui::icons::tools::tests::图标图元数克制` 会拦下图元 >40 的契约图标；超限就直接手绘简化"
        "（用少量 path 表意，如罐体+喷嘴+喷点 9 图元），不要依赖导入的复杂 SVG。",
    ),
    (
        "k:icon-reuse",
        "Clef 要做图标/UI 视觉时，优先怎么做？",
        "先查 `clef-icons.contract.json`（当前 101 枚）里有没有可复用的，直接接线；只有质量不好的才重做成 SVG 契约图标，"
        "不要从零全画。视觉上避免典型 AI 风格，优先复用用户给的对标素材，与项目既有视觉语言一致。",
    ),
    (
        "k:geometry-single-source",
        "Clef 里控件矩形（尤其分层控件）的几何应该怎么声明？",
        "任何控件（尤其分层的）的矩形必须有唯一声明点：绘制、命中检测、光标映射、右键目标、探针输出全部引用同一函数；"
        "禁止在任何处（尤其探针/调试输出）手抄几何公式。",
    ),
]

EVAL_KNOWLEDGE = [
    (
        "ke:verify-flow",
        "Clef 开发版改完源码后，验收的最低标准是什么？",
        ["cargo build -p clef-cli", "clef.exe", "GUI"],
    ),
    (
        "ke:icon-pipeline",
        "Clef 新图标从契约到接线的步骤依次是什么？",
        ["clef-icons.contract.json", "gen_svg_icons.py", "svg_icons_data.rs", "contract_id"],
    ),
    (
        "ke:ui-shot",
        "Clef 做图标评审要出图时，应该走哪条命令？",
        ["ui shot"],
    ),
    (
        "ke:icon-limit",
        "给 Clef 加顶栏图标时，如果路径超过 40 个图元会怎样？",
        ["40", "图元"],
    ),
]


def collect_knowledge() -> tuple[list[dict], list[dict]]:
    train = [
        {"id": i, "source": "charter", "topic": "knowledge", "prompt": q, "response": a, "meta": {}}
        for i, q, a in KNOWLEDGE
    ]
    ev = [
        {"id": i, "source": "charter", "topic": "knowledge", "prompt": q, "response": "",
         "meta": {"expect_any": kw}}
        for i, q, kw in EVAL_KNOWLEDGE
    ]
    return train, ev


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=str(OUT))
    args = ap.parse_args()
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)

    traj_all, tstats = collect_trajectories()
    traj_train = [x for x in traj_all if not split_eval(x["id"])]
    traj_eval = [x for x in traj_all if split_eval(x["id"])]
    commits = collect_commits()
    icons, contract_ids = collect_icons()
    kn_train, kn_eval = collect_knowledge()

    def split(rows: list[dict]) -> tuple[list[dict], list[dict]]:
        tr = [x for x in rows if not split_eval(x["id"])]
        ev = [x for x in rows if split_eval(x["id"])]
        return tr, ev

    c_train, c_eval = split(commits)
    i_train, i_eval = split(icons)

    train = traj_train + c_train + i_train + kn_train
    ev = traj_eval + c_eval + i_eval + kn_eval
    random.Random(17).shuffle(train)

    with open(out / "train.jsonl", "w", encoding="utf-8") as fh:
        for r in train:
            fh.write(json.dumps(r, ensure_ascii=False) + "\n")
    with open(out / "eval.jsonl", "w", encoding="utf-8") as fh:
        for r in ev:
            fh.write(json.dumps(r, ensure_ascii=False) + "\n")

    meta = {
        "contract_ids": sorted(contract_ids),
        "svg_names": sorted(p.name for p in (CLEF / "assets/icons").glob("icon-*.svg")),
    }
    (out / "eval_meta.json").write_text(json.dumps(meta, ensure_ascii=False, indent=2), encoding="utf-8")

    by_topic_tr = collections.Counter(x["topic"] for x in train)
    by_topic_ev = collections.Counter(x["topic"] for x in ev)
    stats = {
        "traj_stats": tstats,
        "commits_total": len(commits),
        "icons_total": len(icons),
        "train": dict(by_topic_tr),
        "eval": dict(by_topic_ev),
        "contract_ids": len(contract_ids),
        "svg_names": len(meta["svg_names"]),
    }
    (out / "stats.json").write_text(json.dumps(stats, ensure_ascii=False, indent=2), encoding="utf-8")

    bad = (out / "train.jsonl").read_text(encoding="utf-8")
    lines = [
        "# CLEF 专属 LoRA 数据集 v0 报告", "",
        "> 聚焦子模块：顶栏接线（topbar.rs / icons/tools.rs）+ 图标契约（clef-icons.contract.json ↔ svg_icons_data.rs）", "",
        f"- 轨迹对（Clef + 顶栏/图标/契约相关）：{len(traj_all)} 条（清洗统计：{dict(tstats)}）",
        f"- git commit → diff：{len(commits)} 条（{len(c_train)} 训 / {len(c_eval)} 评测）",
        f"- 图标契约 → IconDef：{len(icons)} 条（{len(i_train)} 训 / {len(i_eval)} 评测）",
        f"- 规则问答：{len(kn_train)} 训 + {len(kn_eval)} 评测",
        f"- 训练集合计：{len(train)} 条（{dict(by_topic_tr)}）",
        f"- 评测集合计：{len(ev)} 条（{dict(by_topic_ev)}）", "",
        "## 可测指标（首版）",
        "- 契约 id 引用合法率：生成里的 `contract_id` / `i-*` 是否都在 `eval_meta.json.contract_ids`",
        "- 图标命名不一致率：生成里的 `icon-*.svg` 是否都在现有 SVG 清单",
        "- IconDef 结构命中率：给定图标 id 生成时，是否给出该 id 与全部 path（d 前缀）",
        "- 关键事实命中率：流程类评测必须包含关键词（`expect_any`）",
        "- 留出集困惑度 PPL（基座 vs LoRA）",
        "", "## 产物",
        f"- `{out / 'train.jsonl'}` / `{out / 'eval.jsonl'}`",
        f"- `{out / 'eval_meta.json'}`（合法契约 id、SVG 清单、评测约束）",
        "",
    ]
    (out / "report.md").write_text("\n".join(lines), encoding="utf-8")
    print(json.dumps(stats, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
