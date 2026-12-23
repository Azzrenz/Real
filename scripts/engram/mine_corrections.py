"""纠错数据 → Engram 指令卡候选（离线、确定性、可审改）。

输入：D:\\RealData\\datasets\\real-behavior\\v1\\corrections\\corrections-00001.jsonl（1,347 条用户纠错）
输出：D:\\RealData\\engram\\corrections_cards.jsonl（一行一张卡，字段与 exp_instructions 对齐）
   - trigger：反馈里的 ASCII 词(≥3) + 中文短句（2..10 字，去停用）——供 Engram n-gram 查表命中
   - action ："按用户纠错来做：<feedback>"
   - do_not ："别再：<被用户否掉的原答复片段>"
   - evidence：用户最终采纳答复片段（chosen）
人工审：直接编辑/删行输出文件即可（engram 启动时按 card_id 去重加载）。
"""
import json
import re
import hashlib
from pathlib import Path

SRC = Path(r"D:\RealData\datasets\real-behavior\v1\corrections\corrections-00001.jsonl")
OUT = Path(r"D:\RealData\engram\corrections_cards.jsonl")

STOP_CLAUSES = {"可以", "然后", "就是", "但是", "因为", "所以", "这个", "那个", "我们", "你们", "不是", "没有", "什么", "怎么", "已经", "其实", "应该", "需要", "一个", "一下", "这样", "那样", "的话", "如果", "还是"}
ASCII_STOP = {"the", "and", "for", "with", "this", "that", "you", "are", "was", "但是", "http", "https", "com", "json", "true", "false", "null"}


def clip(s: str, n: int) -> str:
    s = " ".join((s or "").split())
    return s if len(s) <= n else s[: n - 1] + "…"


def triggers_of(feedback: str, prompt_before: str):
    out = []
    # ASCII 词（代码/产品名最有区分度）
    words = re.findall(r"[A-Za-z_][A-Za-z0-9_.\-]{2,}", feedback + " " + prompt_before)
    for w in words:
        wl = w.lower()
        if wl in ASCII_STOP or len(w) < 3:
            continue
        if w not in out:
            out.append(w)
        if len(out) >= 6:
            break
    # 中文短句（按标点/空格切，取 2..10 字）
    for c in re.split(r"[，。,.!?！？;；:：\s、\"“”‘’()（）]+", feedback):
        c = c.strip()
        if 2 <= len(c) <= 10 and c not in STOP_CLAUSES and c not in out:
            out.append(c)
        if len(out) >= 10:
            break
    return out[:8]


def main():
    cards = []
    seen_action = {}
    n_skip = 0
    for line in SRC.open(encoding="utf-8"):
        if not line.strip():
            continue
        r = json.loads(line)
        fb = " ".join((r.get("feedback") or "").split())
        if len(fb) < 6:
            n_skip += 1
            continue
        trig = triggers_of(fb, r.get("prompt_before") or "")
        if not trig:
            n_skip += 1
            continue
        action = "按用户纠错来做：" + clip(fb, 150)
        key = action
        if key in seen_action:  # 同一句纠错只留一条，合并 trigger
            old = seen_action[key]
            for t in trig:
                if t not in old["trigger"] and len(old["trigger"]) < 10:
                    old["trigger"].append(t)
            continue
        cid = "corr-" + hashlib.sha1((r.get("id") or fb).encode("utf-8")).hexdigest()[:12]
        rejected = " ".join((r.get("rejected") or "").split())
        chosen = " ".join((r.get("chosen") or "").split())
        card = {
            "card_id": cid,
            "source": "corrections",
            "tier": "T2",
            "kind": "lesson",
            "title": "用户纠错",
            "trigger": trig,
            "action": action,
            "evidence": ("采纳答复：" + clip(chosen, 110)) if chosen else "用户纠错（real-behavior/v1）",
            "do_not": ("别再：" + clip(rejected, 100)) if rejected else "",
            "verify": "",
            "scope": "同类任务先按用户纠正的做法",
        }
        seen_action[key] = card
        cards.append(card)

    OUT.parent.mkdir(parents=True, exist_ok=True)
    with OUT.open("w", encoding="utf-8", newline="\n") as f:
        for c in cards:
            f.write(json.dumps(c, ensure_ascii=False) + "\n")
    print(f"wrote {len(cards)} cards -> {OUT} (skipped {n_skip})")


if __name__ == "__main__":
    main()
