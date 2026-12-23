r"""构建本地验证器后训练数据：从评价体系 + 真实轨迹生成 SFT 样本。

输出 D:\RealData\posttrain\verifier.jsonl，字段 instruction / input / output。
样本三类：
- 正例：判据的 criteria + verify 当证据 → 输出命中判据与通过结论。
- 负例：无关证据或空证据 → 输出 pending/blocking。
- 轨迹：真实回合的 goal / scenario / evidence / outcome / reward（有就并入）。
一条经验多场景：scenario 取判据的 scenarios 任一，避免绑死 DAW。
"""
import json
import random
from pathlib import Path

RUBRIC = Path(r'D:\RealData\eval\rubric.jsonl')
TRAJ = Path(r'D:\RealData\eval\trajectories.jsonl')
OUT = Path(r'D:\RealData\posttrain\verifier.jsonl')

INSTR = (
    '你是本地辅助验证器。给定任务、场景和证据，输出严格 JSON：'
    '{"verdict":"ship|needs_work|blocking","rubric_ids":["..."],"reason":"一句话"}。'
    '只认证据里明确出现的事实；没有证据就判 pending/blocking，不要脑补。'
)


def clip(s, n):
    s = ' '.join((s or '').split())
    return s if len(s) <= n else s[:n] + '…'


def row(inp, verdict, ids, reason):
    return {
        'instruction': INSTR,
        'input': inp,
        'output': json.dumps(
            {'verdict': verdict, 'rubric_ids': ids, 'reason': clip(reason, 90)},
            ensure_ascii=False,
        ),
    }


def main():
    items = [json.loads(l) for l in RUBRIC.read_text(encoding='utf-8').splitlines() if l.strip()] if RUBRIC.exists() else []
    rng = random.Random(20261219)
    out = []
    for it in items:
        scenarios = it.get('scenarios') or ['general']
        sc = scenarios[0]
        goal = clip(it.get('title', ''), 80)
        kw = ' '.join((it.get('keywords') or [])[:5])
        pos = f"任务：{goal}\n场景：{sc}\n证据：{clip(it.get('criteria',''),180)} {clip(it.get('verify',''),90)} {kw}"
        out.append(row(pos, 'ship', [it['id']], '判据与验证步骤在证据中明确出现'))
        neg = f"任务：{goal}\n场景：{sc}\n证据：无有效证据，仅有空泛描述"
        out.append(row(neg, 'blocking', [], '未提供可验证的证据'))
    if TRAJ.exists():
        for line in TRAJ.read_text(encoding='utf-8').splitlines():
            if not line.strip():
                continue
            try:
                t = json.loads(line)
            except Exception:
                continue
            v = t.get('verdict', 'blocking')
            out.append(row(
                f"任务：{clip(t.get('goal',''),120)}\n场景：{t.get('scenario','general')}\n证据：{clip(t.get('evidence',''),300)}",
                v,
                t.get('rubric_ids', [])[:8],
                f"真实轨迹 reward={t.get('reward',0)} outcome={t.get('outcome')}",
            ))
    rng.shuffle(out)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    with OUT.open('w', encoding='utf-8', newline='\n') as f:
        for r in out:
            f.write(json.dumps(r, ensure_ascii=False) + '\n')
    from collections import Counter
    print('wrote', len(out), '->', OUT, Counter(json.loads(r['output'])['verdict'] for r in out))


if __name__ == '__main__':
    main()
