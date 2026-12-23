# -*- coding: utf-8 -*-
"""构建指令卡向量表（bge-m3 @ 8082）→ D:\\RealData\\engram\\cards_vec.bin

供 Real 服务端 `agent/memory/engram.rs` 做**进程内语义查表**：
1226 张指令卡 × 1024 维归一化 float32 ≈ 5MB；查询时 Rust 直接 HTTP 调 8082 取 query 向量，
再与这张矩阵做点积（纯 CPU 毫秒级）——不再起 Python 子进程、不加载 174MB 的多路索引。

读取顺序与 Rust 侧严格一致：exp_instructions.jsonl → exp_daw_instructions.jsonl，逐行（跳过空行）。
文本也用同一拼法：trigger（空格连接）+ title + action + scope。

用法: python scripts/engram/embed_cards.py
"""
import json
import os
import sys
import urllib.request
from array import array

DATA = r"D:\606\2026-12-17-23-02-05\data"
OUT_DIR = r"D:\RealData\engram"
OUT_BIN = os.path.join(OUT_DIR, "cards_vec.bin")
OUT_META = os.path.join(OUT_DIR, "cards_meta.json")
EMB_URL = "http://127.0.0.1:8082/v1/embeddings"
EMB_MODEL = "bge-m3"
BATCH = 32


def load_cards():
    cards = []
    for fn in ("exp_instructions.jsonl", "exp_daw_instructions.jsonl"):
        p = os.path.join(DATA, fn)
        if not os.path.exists(p):
            continue
        for line in open(p, encoding="utf-8"):
            if not line.strip():
                continue
            try:
                cards.append(json.loads(line))
            except Exception:
                pass  # Rust 侧同样逐行忽略解析失败行
    return cards


def card_text(c):
    return " ".join([
        " ".join(c.get("trigger") or []),
        c.get("title") or "",
        c.get("action") or "",
        c.get("scope") or "",
    ])


def embed(texts):
    body = json.dumps({"model": EMB_MODEL, "input": texts}).encode("utf-8")
    req = urllib.request.Request(EMB_URL, data=body, headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=120) as r:
        data = json.load(r)
    return [d["embedding"] for d in data["data"]]


def main():
    cards = load_cards()
    if not cards:
        print("没有读到指令卡（数据目录缺失？）")
        return 1
    texts = [card_text(c) for c in cards]
    vecs = []
    for i in range(0, len(texts), BATCH):
        vecs.extend(embed(texts[i:i + BATCH]))
        print(f"  {min(i + BATCH, len(texts))}/{len(texts)}", flush=True)
    dim = len(vecs[0])
    buf = array("f")
    for v in vecs:
        n = sum(x * x for x in v) ** 0.5 or 1.0
        for x in v:
            buf.append(x / n)
    os.makedirs(OUT_DIR, exist_ok=True)
    with open(OUT_BIN, "wb") as f:
        if sys.byteorder != "little":
            buf.byteswap()
        buf.tofile(f)
    meta = {
        "count": len(cards),
        "dim": dim,
        "model": EMB_MODEL,
        "text_version": "v1",
        "src": sorted(os.listdir(DATA))[:0],
    }
    with open(OUT_META, "w", encoding="utf-8") as f:
        json.dump(meta, f, ensure_ascii=False, indent=1)
    print("wrote", OUT_BIN, os.path.getsize(OUT_BIN), "bytes; meta:", meta["count"], "x", meta["dim"])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
