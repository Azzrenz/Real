#!/usr/bin/env python3
"""Real 行为数据首版 LoRA 训练器（CPU 可跑，先验证数据飞轮）。

输入：D:/RealData/datasets/real-behavior/v1/sft_pairs/*.jsonl
输出：D:/RealData/models/real-behavior-v0/{adapter,report.md,metrics.json,train_samples.jsonl,eval_samples.jsonl}

只做一件事：把 2 万条 SFT 对筛成干净训练集，训一个 0.5B 的 LoRA 小适配器，
并在留出集上对比基座/适配器的困惑度与两条示例生成。不引入云服务。
"""
from __future__ import annotations

import argparse
import json
import math
import os
import random
import re
import sys
import time
from pathlib import Path

os.environ.setdefault("HF_HUB_OFFLINE", "1")
os.environ.setdefault("TRANSFORMERS_OFFLINE", "1")

import torch
from peft import LoraConfig, get_peft_model
from transformers import AutoModelForCausalLM, AutoTokenizer

BASE = Path(r"C:\Users\Administrator\.cache\huggingface\hub\models--Qwen--Qwen2.5-0.5B-Instruct\snapshots\7ae557604adf67be50417f59c2c2f167def9a775")
DATA = Path(r"D:\RealData\datasets\real-behavior\v1\sft_pairs")
OUT = Path(r"D:\RealData\models\real-behavior-v0")

BAD_PAT = re.compile(
    r"(<system-reminder|<user_query|<task-notification|\[SYSTEM NOTIFICATION|"
    r"额度已用尽|Tool .* not found|Model error retry|API Error|rate limit|"
    r"\[SECRET\]|\[图片数据|图片数据已省略|内容较长，已显示前|"
    r"已截断 \d+ 字|…\[|<!--|\.meta.json|<\|)",
    re.I,
)
CODE_FENCE = re.compile(r"```")


def load_pairs() -> list[dict]:
    rows = []
    for f in sorted(DATA.glob("*.jsonl")):
        with open(f, encoding="utf-8") as fh:
            for line in fh:
                try:
                    o = json.loads(line)
                except Exception:
                    continue
                p = (o.get("prompt") or "").strip()
                r = (o.get("response") or "").strip()
                if not p or not r:
                    continue
                rows.append({
                    "prompt": p, "response": r,
                    "source": o.get("source") or "unknown",
                    "created_at": o.get("created_at") or "",
                    "tool_calls": int(o.get("tool_calls") or 0),
                })
    return rows


def quality(row: dict) -> tuple[bool, str]:
    p, r = row["prompt"], row["response"]
    if BAD_PAT.search(p) or BAD_PAT.search(r):
        return False, "注入/报错/脱敏/截断污染"
    if len(p) < 8 or len(p) > 1400:
        return False, "提问长度越界"
    if len(r) < 24 or len(r) > 2400:
        return False, "回复长度越界"
    if len(CODE_FENCE.findall(r)) % 2 != 0:
        return False, "代码围栏不成对"
    if r.startswith(("让我先", "我先看看", "正在读取")) and len(r) < 80:
        return False, "过程性空回复"
    if p in {"继续", "嗯", "好的", "？", "?"}:
        return False, "无上下文的追问"
    han = sum("\u4e00" <= c <= "\u9fff" for c in p + r)
    if han < 20 and len(p + r) > 200:
        return False, "疑似非中文语料"
    return True, "ok"


def build_split(max_train: int, eval_n: int, seed: int):
    rows = load_pairs()
    rejected: dict[str, int] = {}
    good = []
    seen = set()
    for row in rows:
        ok, why = quality(row)
        if not ok:
            rejected[why] = rejected.get(why, 0) + 1
            continue
        key = re.sub(r"\s+", "", row["prompt"])[:200] + "\x00" + re.sub(r"\s+", "", row["response"])[:200]
        if key in seen:
            rejected["重复样本"] = rejected.get("重复样本", 0) + 1
            continue
        seen.add(key)
        good.append(row)

    random.Random(seed).shuffle(good)
    # 分层留出：每个来源都留一点，避免评价集被 workflow 一种风格占满。
    by_src: dict[str, list[dict]] = {}
    for r in good:
        by_src.setdefault(r["source"], []).append(r)
    ev = []
    for src, items in by_src.items():
        n = max(3, min(len(items) // 12, max(1, eval_n // max(1, len(by_src)))))
        ev.extend(items[:n])
        by_src[src] = items[n:]
    random.Random(seed + 1).shuffle(ev)
    ev = ev[:eval_n]
    ev_keys = {id(x) for x in ev}
    pool = [x for x in good if id(x) not in ev_keys]
    # 首版按来源配比：workflow 多、workbuddy 稳、real 少而精。
    quota = {"workflow": 0.62, "workbuddy": 0.28, "real": 0.10}
    train = []
    for src, ratio in quota.items():
        items = by_src.get(src, [])
        take = min(len(items), int(max_train * ratio))
        train.extend(items[:take])
    if len(train) < max_train:
        rest = [x for x in pool if x not in train]
        train.extend(rest[: max_train - len(train)])
    random.Random(seed + 2).shuffle(train)
    return train, ev, {
        "raw_pairs": len(rows),
        "kept": len(good),
        "rejected": rejected,
        "by_source_train": {s: sum(1 for r in train if r["source"] == s) for s in quota},
    }


def encode(tokenizer, row: dict, max_len: int):
    prompt = tokenizer.apply_chat_template(
        [{"role": "user", "content": row["prompt"]}],
        tokenize=False, add_generation_prompt=True,
    )
    p_ids = tokenizer(prompt, add_special_tokens=False)["input_ids"]
    a_ids = tokenizer(row["response"], add_special_tokens=False)["input_ids"] + [tokenizer.eos_token_id]
    if len(p_ids) + len(a_ids) > max_len:
        keep = max_len - len(a_ids)
        if keep < 32:
            a_ids = a_ids[:max_len - 32]
            keep = max_len - len(a_ids)
        p_ids = p_ids[:keep]
    ids = p_ids + a_ids
    labels = [-100] * len(p_ids) + a_ids
    return {"input_ids": ids, "labels": labels}


def collate(batch, pad_id):
    n = max(len(x["input_ids"]) for x in batch)
    ids = torch.full((len(batch), n), pad_id, dtype=torch.long)
    lab = torch.full((len(batch), n), -100, dtype=torch.long)
    att = torch.zeros((len(batch), n), dtype=torch.long)
    for i, x in enumerate(batch):
        k = len(x["input_ids"])
        ids[i, :k] = torch.tensor(x["input_ids"])
        lab[i, :k] = torch.tensor(x["labels"])
        att[i, :k] = 1
    return {"input_ids": ids, "labels": lab, "attention_mask": att}


@torch.no_grad()
def perplexity(model, batches, device):
    model.eval()
    losses = []
    for b in batches:
        out = model(input_ids=b["input_ids"].to(device), labels=b["labels"].to(device),
                    attention_mask=b["attention_mask"].to(device))
        losses.append(float(out.loss))
    model.train()
    return math.exp(min(20.0, sum(losses) / max(1, len(losses)))), sum(losses) / max(1, len(losses))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--max-train", type=int, default=1600)
    ap.add_argument("--eval-n", type=int, default=120)
    ap.add_argument("--epochs", type=float, default=1.0)
    ap.add_argument("--batch", type=int, default=4)
    ap.add_argument("--accum", type=int, default=4)
    ap.add_argument("--lr", type=float, default=1e-4)
    ap.add_argument("--max-len", type=int, default=768)
    ap.add_argument("--threads", type=int, default=12)
    ap.add_argument("--seed", type=int, default=17)
    args = ap.parse_args()

    torch.set_num_threads(args.threads)
    random.seed(args.seed)
    OUT.mkdir(parents=True, exist_ok=True)
    train_rows, eval_rows, stats = build_split(args.max_train, args.eval_n, args.seed)
    print(f"[data] raw={stats['raw_pairs']} kept={stats['kept']} train={len(train_rows)} eval={len(eval_rows)}")
    print(f"[data] rejected={stats['rejected']}")
    print(f"[data] by_source={stats['by_source_train']}", flush=True)

    tokenizer = AutoTokenizer.from_pretrained(str(BASE), trust_remote_code=False)
    if tokenizer.pad_token_id is None:
        tokenizer.pad_token = tokenizer.eos_token
    model = AutoModelForCausalLM.from_pretrained(str(BASE), torch_dtype=torch.float32)
    device = torch.device("cpu")
    model.to(device)
    model.train()

    ev_data = [encode(tokenizer, r, args.max_len) for r in eval_rows]
    ev_batches = [collate(ev_data[i:i + args.batch], tokenizer.pad_token_id)
                  for i in range(0, len(ev_data), args.batch)]
    t0 = time.time()
    base_ppl, base_loss = perplexity(model, ev_batches, device)
    print(f"[eval] base ppl={base_ppl:.3f} loss={base_loss:.4f} ({time.time()-t0:.1f}s)", flush=True)

    prompts = [
        "把下面这段需求拆成可执行步骤：给 Real 的聊天输入框加一个语音按钮，点一下开始录音，再点一下发送。",
        "用户说：不对，不是这样，我让你别改 WASAPI。请回答你下一步怎么做。",
    ]
    def generate(m):
        out = []
        for p in prompts:
            text = tokenizer.apply_chat_template(
                [{"role": "user", "content": p}], tokenize=False, add_generation_prompt=True)
            ids = tokenizer(text, add_special_tokens=False)["input_ids"]
            with torch.no_grad():
                gen = m.generate(torch.tensor([ids]), max_new_tokens=64, do_sample=False,
                                 pad_token_id=tokenizer.pad_token_id)
            out.append(tokenizer.decode(gen[0][len(ids):], skip_special_tokens=True))
        return out
    base_gen = generate(model)
    print("[gen] base done", flush=True)

    lora = LoraConfig(
        r=8, lora_alpha=16, lora_dropout=0.05, bias="none", task_type="CAUSAL_LM",
        target_modules=["q_proj", "k_proj", "v_proj", "o_proj", "gate_proj", "up_proj", "down_proj"],
    )
    model = get_peft_model(model, lora)
    model.print_trainable_parameters()

    train_data = [encode(tokenizer, r, args.max_len) for r in train_rows]
    optimizer = torch.optim.AdamW([p for p in model.parameters() if p.requires_grad], lr=args.lr)
    steps = max(1, int(math.ceil(len(train_data) / args.batch / args.accum) * args.epochs))
    scheduler = torch.optim.lr_scheduler.CosineAnnealingLR(optimizer, T_max=steps)
    model.train()
    t0 = time.time()
    done = 0
    running = 0.0
    for ep in range(int(math.ceil(args.epochs))):
        order = list(range(len(train_data)))
        random.shuffle(order)
        for i in range(0, len(order), args.batch):
            chunk = [train_data[j] for j in order[i:i + args.batch]]
            b = collate(chunk, tokenizer.pad_token_id)
            out = model(input_ids=b["input_ids"], labels=b["labels"], attention_mask=b["attention_mask"])
            (out.loss / args.accum).backward()
            running += float(out.loss)
            done += 1
            if done % args.accum == 0:
                torch.nn.utils.clip_grad_norm_([p for p in model.parameters() if p.requires_grad], 1.0)
                optimizer.step()
                scheduler.step()
                optimizer.zero_grad(set_to_none=True)
            if done % 50 == 0:
                print(f"[train] {done}/{len(order)} loss={running/done:.4f} ({time.time()-t0:.0f}s)", flush=True)
    adapter = OUT / "adapter"
    model.save_pretrained(str(adapter))
    tokenizer.save_pretrained(str(adapter))
    t1 = time.time()
    tuned_ppl, tuned_loss = perplexity(model, ev_batches, device)
    tuned_gen = generate(model)
    print(f"[eval] tuned ppl={tuned_ppl:.3f} loss={tuned_loss:.4f} ({time.time()-t1:.1f}s)", flush=True)

    metrics = {
        "base_model": str(BASE), "adapter": str(adapter),
        "train_samples": len(train_rows), "eval_samples": len(eval_rows),
        "steps": steps, "epochs": args.epochs, "lr": args.lr,
        "base_ppl": base_ppl, "tuned_ppl": tuned_ppl,
        "base_loss": base_loss, "tuned_loss": tuned_loss,
        "base_generation": base_gen, "tuned_generation": tuned_gen,
        "stats": stats, "train_seconds": time.time() - t0 - (time.time() - t1),
    }
    (OUT / "metrics.json").write_text(json.dumps(metrics, ensure_ascii=False, indent=2), encoding="utf-8")
    with open(OUT / "train_samples.jsonl", "w", encoding="utf-8") as fh:
        for r in train_rows: fh.write(json.dumps(r, ensure_ascii=False) + "\n")
    with open(OUT / "eval_samples.jsonl", "w", encoding="utf-8") as fh:
        for r in eval_rows: fh.write(json.dumps(r, ensure_ascii=False) + "\n")
    lines = [
        "# Real 行为 LoRA v0 报告", "",
        f"- 基座：`{BASE}`", f"- 适配器：`{adapter}`",
        f"- 训练样本：{len(train_rows)}；留出评测：{len(eval_rows)}；步数：{steps}",
        f"- 耗时：约 {metrics['train_seconds']:.0f} 秒（CPU）", "",
        "## 数据筛选", "",
        f"- 原始 SFT 对：{stats['raw_pairs']}；通过清洗：{stats['kept']}",
        f"- 过滤原因：{stats['rejected']}",
        f"- 训练来源配比：{stats['by_source_train']}", "",
        "## 评测", "",
        f"| 项目 | 基座 | LoRA |", "|---|---:|---:|",
        f"| 困惑度 PPL | {base_ppl:.3f} | {tuned_ppl:.3f} |",
        f"| 损失 | {base_loss:.4f} | {tuned_loss:.4f} |", "",
        "## 示例生成", "",
    ]
    for i, p in enumerate(prompts):
        lines.extend([f"### 提示 {i+1}：{p}", "", "**基座**：", base_gen[i], "", "**LoRA**：", tuned_gen[i], ""])
    (OUT / "report.md").write_text("\n".join(lines), encoding="utf-8")
    print("[done]", OUT, flush=True)


if __name__ == "__main__":
    main()
