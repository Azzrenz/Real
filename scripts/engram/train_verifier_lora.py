r"""本地小模型后训练：Qwen2.5-0.5B-Instruct + LoRA，学「验证器/判据路由」。

数据：D:\RealData\posttrain\verifier.jsonl（由 build_posttrain_data.py 生成）
输出：D:\RealData\posttrain\verifier-lora（只存 adapter，基座不落本地）
用途：把推理端重复的「审证据→选判据→定结论」内化到权重里；Real 运行时仍走确定性 evaluate。
"""
import json
import os
import time
os.environ.setdefault('USE_HUB_KERNELS', 'NO')
from pathlib import Path

os.environ.setdefault('HF_ENDPOINT', 'https://hf-mirror.com')

import torch
from torch.utils.data import Dataset, DataLoader
from transformers import AutoModelForCausalLM, AutoTokenizer
from peft import LoraConfig, get_peft_model

MODEL = 'Qwen/Qwen2.5-0.5B-Instruct'
DATA = Path(r'D:\RealData\posttrain\verifier.jsonl')
OUT = Path(r'D:\RealData\posttrain\verifier-lora')
MAX_LEN = 512
EPOCHS = 2
LR = 1.5e-4
BATCH = 4


class SFT(Dataset):
    def __init__(self, path, tok):
        self.rows = [json.loads(l) for l in path.read_text(encoding='utf-8').splitlines() if l.strip()]
        self.tok = tok

    def __len__(self):
        return len(self.rows)

    def __getitem__(self, i):
        r = self.rows[i]
        prompt = f"{r['instruction']}\n\n{r['input']}\n\n答案："
        target = r['output']
        p = self.tok(prompt, add_special_tokens=False)['input_ids']
        t = self.tok(target, add_special_tokens=False)['input_ids'] + [self.tok.eos_token_id]
        ids = (p + t)[:MAX_LEN]
        labels = ([-100] * len(p) + t)[:MAX_LEN]
        return {'input_ids': ids, 'labels': labels, 'attention_mask': [1] * len(ids)}


def collate(batch):
    n = max(len(x['input_ids']) for x in batch)
    ids, labels, mask = [], [], []
    for x in batch:
        pad = n - len(x['input_ids'])
        ids.append(x['input_ids'] + [0] * pad)
        labels.append(x['labels'] + [-100] * pad)
        mask.append(x['attention_mask'] + [0] * pad)
    return {
        'input_ids': torch.tensor(ids),
        'labels': torch.tensor(labels),
        'attention_mask': torch.tensor(mask),
    }


def main():
    t0 = time.time()
    print('data:', DATA, 'exists', DATA.exists(), flush=True)
    tok = AutoTokenizer.from_pretrained(MODEL, trust_remote_code=False)
    print('tokenizer ok', round(time.time() - t0, 1), flush=True)
    base = AutoModelForCausalLM.from_pretrained(
        MODEL, dtype=torch.float16 if torch.cuda.is_available() else torch.float32,
        trust_remote_code=False,
    )
    device = 'cuda' if torch.cuda.is_available() else 'cpu'
    base.to(device)
    print('base on', device, round(time.time() - t0, 1), flush=True)
    lora = LoraConfig(
        r=16, lora_alpha=32, lora_dropout=0.05, bias='none',
        target_modules=['q_proj', 'k_proj', 'v_proj', 'o_proj'],
        task_type='CAUSAL_LM',
    )
    model = get_peft_model(base, lora)
    model.print_trainable_parameters()
    ds = SFT(DATA, tok)
    dl = DataLoader(ds, batch_size=BATCH, shuffle=True, collate_fn=collate)
    opt = torch.optim.AdamW(model.parameters(), lr=LR, weight_decay=0.0)
    model.train()
    step = 0
    for ep in range(EPOCHS):
        total = 0.0
        for b in dl:
            b = {k: v.to(device) for k, v in b.items()}
            out = model(**b)
            loss = out.loss
            opt.zero_grad()
            loss.backward()
            torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
            opt.step()
            total += loss.item()
            step += 1
        print('epoch', ep + 1, 'loss', round(total / max(1, len(dl)), 4), flush=True)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    model.save_pretrained(str(OUT))
    tok.save_pretrained(str(OUT))
    print('saved', OUT, 'steps', step, 'sec', round(time.time() - t0, 1), flush=True)


if __name__ == '__main__':
    main()
