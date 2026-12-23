r"""把 Cubase 15 手册 + 工程经验卡 + 工作流种子，编成一份可检索的「评价体系」清单。

输出：D:\RealData\eval\rubric.jsonl
字段：id / source / kind / title / keywords / criteria / targets / verify / weight / ref / scenarios

- source=cubase15：功能语义真值（厂家手册），每条=手册一章，keywords 取章标题 + 二级节标题。
- source=experience：写代码/工具的实战经验（coding_experience.jsonl）。
- source=workflow：做事方法（workflows/seed.jsonl）。
- source=correction：用户纠错（corrections_cards.jsonl），按触发词映射多场景。
"""
import json
import re
from pathlib import Path

HANDBOOK = Path(r"D:\FOAS\docs\refs\cubase15-manual")
EXPERIENCE = Path(r"D:\RealData\engram\coding_experience.jsonl")
WORKFLOWS = Path(r"D:\RealData\workflows\seed.jsonl")
CORRECTIONS = Path(r"D:\RealData\engram\corrections_cards.jsonl")
OUT = Path(r"D:\RealData\eval\rubric.jsonl")

# 一条经验可落在多个场景；按类别映射，不把经验绑死在 DAW 上。
SCENARIOS = {
    "cubase15": ["daw", "audio", "ui"],
    "workflow": ["daw", "agent", "workflow"],
}
CATEGORY_SCENARIOS = {
    "rust": "coding", "cargo": "coding", "build": "build", "compile": "build",
    "python": "coding", "sqlx": "coding", "sqlite": "database", "database": "database",
    "frontend": "ui", "css": "ui", "react": "ui", "design-system": "ui", "theming": "ui",
    "bat": "shell", "windows": "shell", "crlf": "shell", "encoding": "shell", "tools": "shell",
    "retrieval": "agent", "memory": "agent", "context": "agent", "agent": "agent",
    "debugging": "debug", "verification": "debug", "testing": "debug",
    "network": "ops", "release": "ops", "tauri": "ops", "desktop": "ops",
    "methodology": "general", "general": "general",
}

def scenarios_for_categories(cats):
    out = []
    for c in cats:
        sc = CATEGORY_SCENARIOS.get(c.lower())
        if sc and sc not in out:
            out.append(sc)
    if not out:
        out = ["general"]
    if "agent" in out and "general" not in out:
        out.append("general")
    return out

HEAD = re.compile(r"^##\s+(\d+)\s+(.+?)\s+—\s+(.+?)\s*$")
SUB = re.compile(r"^-\s+(.+?)\s+·\s+p\d+")


def clip(s, n):
    s = " ".join((s or "").split())
    return s if len(s) <= n else s[:n] + "…"


def cubase_items():
    if not HANDBOOK.is_dir():
        return []
    items = []
    for md in sorted(HANDBOOK.glob("20261218-Cubase15-手册-*.md")):
        if md.name.endswith("00-总览.md") or md.name.endswith("README.md"):
            continue
        lines = md.read_text(encoding="utf-8").splitlines()
        cur = None
        for i, line in enumerate(lines):
            m = HEAD.match(line)
            if m:
                if cur:
                    items.append(cur)
                num, en, zh = m.group(1), m.group(2).strip(), m.group(3).strip()
                cur = {
                    "id": "cb:" + num,
                    "source": "cubase15",
                    "kind": "capability",
                    "title": zh,
                    "keywords": [zh, en, f"第{num}章"],
                    "criteria": "",
                    "targets": [],
                    "verify": "按手册章内二级节与插图逐项验收；功能语义以手册原文为准。",
                    "weight": 1.0,
                    "ref": f"docs/refs/cubase15-manual/{md.name}#{num}",
                    "scenarios": SCENARIOS["cubase15"],
                }
                continue
            if not cur:
                continue
            if line.startswith("**要点**"):
                pts = []
                for x in lines[i + 1:]:
                    if x.startswith("**FOAS 落点**") or x.startswith("**二级节"):
                        break
                    if x.startswith("- "):
                        pts.append(x[2:].strip())
                cur["criteria"] = clip("；".join(pts), 420)
            elif line.startswith("**FOAS 落点**"):
                cur["targets"] = re.findall(r"`([^`]+)`", line)
            elif line.startswith("**二级节"):
                for x in lines[i + 1:]:
                    if not x.strip():
                        continue
                    sm = SUB.match(x)
                    if not sm:
                        break
                    cur["keywords"].append(sm.group(1).strip())
        if cur:
            items.append(cur)
    return items


def experience_items():
    if not EXPERIENCE.exists():
        return []
    out = []
    for line in EXPERIENCE.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        c = json.loads(line)
        out.append({
            "id": "exp:" + c["card_id"],
            "source": "experience",
            "kind": "lesson",
            "title": c.get("title", ""),
            "keywords": list(c.get("trigger", [])) + list(c.get("categories", [])),
            "criteria": clip(c.get("action", ""), 420),
            "targets": [],
            "verify": clip(c.get("verify", ""), 180),
            "weight": 0.6,
            "ref": "D:\\RealData\\engram\\coding_experience.jsonl",
            "scenarios": scenarios_for_categories(c.get("categories", [])),
        })
    return out


def workflow_items():
    if not WORKFLOWS.exists():
        return []
    out = []
    for line in WORKFLOWS.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        c = json.loads(line)
        steps = c.get("steps", [])
        out.append({
            "id": "wf:" + c["id"],
            "source": "workflow",
            "kind": "workflow",
            "title": c.get("name", ""),
            "keywords": list(c.get("when", [])),
            "criteria": clip(" → ".join(steps), 420),
            "targets": [],
            "verify": clip("；".join(c.get("verify", []) or c.get("watch", [])), 180),
            "weight": 0.8,
            "ref": "D:\\RealData\\workflows\\seed.jsonl",
            "scenarios": SCENARIOS["workflow"],
        })
    return out


def correction_items():
    if not CORRECTIONS.exists():
        return []
    out = []
    for line in CORRECTIONS.read_text(encoding='utf-8').splitlines():
        if not line.strip():
            continue
        try:
            c = json.loads(line)
        except Exception:
            continue
        trigger = [str(x) for x in (c.get('trigger') or [])]
        text = ' '.join(trigger + [c.get('title', ''), c.get('action', ''), c.get('scope', '')])
        cats = scenarios_for_text(text)
        out.append({
            'id': 'corr:' + c['card_id'],
            'source': 'correction',
            'kind': 'lesson',
            'title': clip(c.get('title', '') or '用户纠错', 80),
            'keywords': trigger[:16],
            'criteria': clip(c.get('action', ''), 420),
            'targets': [],
            'verify': clip(c.get('verify', ''), 180),
            'weight': 0.45,
            'ref': 'D:\\RealData\\engram\\corrections_cards.jsonl',
            'scenarios': cats,
        })
    return out


def scenarios_for_text(text):
    t = text.lower()
    out = []
    rules = [
        ('daw', ['cubase', 'daw', 'asio', 'vst', 'midi', '轨道', '录音', '音频', '混音', '推子', '播放', '走带']),
        ('ui', ['界面', '按钮', '菜单', '右键', '滚动', '空白', '窗口', '布局', 'ui', '颜色']),
        ('shell', ['bat', 'cmd', 'powershell', '命令行', '路径', '编码', '乱码', 'crlf']),
        ('coding', ['rust', 'cargo', '编译', 'tsc', '前端', 'python', 'sqlx', '迁移', '表']),
        ('debug', ['报错', '失败', '卡住', '错误', '崩溃', '空白', '不生效', '修复']),
        ('agent', ['记忆', '检索', '插话', '附件', '摘要', '工作流', 'agent']),
    ]
    for sc, words in rules:
        if any(w in t for w in words) and sc not in out:
            out.append(sc)
    if not out:
        out = ['general']
    return out


def main():
    items = cubase_items() + experience_items() + workflow_items() + correction_items()
    OUT.parent.mkdir(parents=True, exist_ok=True)
    with OUT.open("w", encoding="utf-8", newline="\n") as f:
        for it in items:
            f.write(json.dumps(it, ensure_ascii=False) + "\n")
    from collections import Counter
    print("wrote", len(items), "->", OUT, dict(Counter(i["source"] for i in items)))


if __name__ == "__main__":
    main()
