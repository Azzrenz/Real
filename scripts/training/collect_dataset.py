#!/usr/bin/env python3
"""Real 行为数据采集器：把 Real 自己的会话 + WorkBuddy / WorkFlow 的本地记录
统一清洗成可训练的 JSONL 素材（只读源数据，不改动任何原始记录）。

输出目录结构：
  <out>/conversations/*.jsonl   完整多轮轨迹（user / assistant[tool_calls] / tool）
  <out>/sft_pairs/*.jsonl       每个用户回合抽出的「提问 → 最终答复」纯文本对
  <out>/corrections/*.jsonl     「用户纠错 → 改后答复」候选偏好对（启发式初筛，供后续 DPO）
  <out>/manifest.json           分片清单、参数与源文件指纹
  <out>/report.md               本次统计报告

用法：
  python scripts/training/collect_dataset.py --out D:/RealData/datasets/real-behavior/v1
  python scripts/training/collect_dataset.py --out ... --workbuddy-root ... --real-db ...
"""
from __future__ import annotations

import argparse
import collections
import hashlib
import json
import os
import re
import sqlite3
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

# ---------- 清洗规则 ----------

SYS_REMINDER_RE = re.compile(r"<system-reminder\b[^>]*>.*?</system-reminder>", re.S | re.I)
SYS_REMINDER_SELF_RE = re.compile(r"<system-reminder\b[^>]*/>", re.I)
USER_QUERY_RE = re.compile(r"<user_query>(.*?)</user_query>", re.S | re.I)
TEAMMATE_RE = re.compile(r"<teammate-message\b[^>]*>(.*?)</teammate-message>", re.S | re.I)
DATA_URL_RE = re.compile(r"data:image/[a-zA-Z0-9.+-]+;base64,[A-Za-z0-9+/=\s]{200,}")
SECRET_RES = [
    re.compile(r"\bsk-(?:proj-|ant-)?[A-Za-z0-9_-]{16,}\b"),
    re.compile(r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}\b"),
    re.compile(r"\bgithub_pat_[A-Za-z0-9_]{20,}\b"),
    re.compile(r"\bxox[baprs]-[A-Za-z0-9-]{10,}\b"),
    re.compile(r"\bAKIA[0-9A-Z]{16}\b"),
    re.compile(r"(?i)\bBearer\s+[A-Za-z0-9._~+/=-]{20,}"),
    re.compile(r"(?i)\b(api[_-]?key|access[_-]?token|secret[_-]?key|password|passwd)\b\s*[:=]\s*[\"']?[A-Za-z0-9_\-./+=]{8,}[\"']?"),
]
CORRECTION_RE = re.compile(
    r"(不对|不是这样|不是这个|不是让你|错了|搞错|弄错|不行|不要这样|别这样|重来|重新来|还是不行|"
    r"为什么没|怎么没|谁让你|我没让|不用改|别改|理解错|看错|漏了|没修好|又坏|回退|撤销|"
    r"你搞什么|说了不要|我说的是|不是我要的|that'?s wrong|not what I|incorrect|didn'?t ask|why did you|revert)",
    re.I,
)
ERROR_TEXT_RE = re.compile(
    r"(额度已用尽|Tool .* not found|Model error retry|API Error|rate limit|429|ECONNREFUSED|"
    r"Tool Not Found|is not available|request timed out)",
    re.I,
)
SKIP_USER_RE = re.compile(r"(<task-notification\b|<user-prompt-submit-hook\b|\[SYSTEM NOTIFICATION)", re.I)


def now_iso(ts_ms: int | float | None) -> str:
    if not ts_ms:
        return ""
    try:
        v = float(ts_ms)
        if v > 1e12:
            v /= 1000.0
        return datetime.fromtimestamp(v, tz=timezone.utc).isoformat()
    except Exception:
        return ""


def clean_common(text: str) -> tuple[str, int]:
    """去 data-url 大图、脱敏密钥；返回 (文本, 脱敏次数)。"""
    if not text:
        return "", 0
    t = text.replace("\r\n", "\n").replace("\r", "\n").replace("\x00", "")
    t = DATA_URL_RE.sub("[图片数据已省略]", t)
    n = 0
    for rx in SECRET_RES:
        t, k = rx.subn("[SECRET]", t)
        n += k
    return t, n


def strip_injections(raw: str) -> str:
    t = SYS_REMINDER_RE.sub("", raw)
    t = SYS_REMINDER_SELF_RE.sub("", t)
    return t.strip()


def extract_user_text(raw: str) -> tuple[str, bool]:
    """返回 (用户真实输入, 是否是 teammate/自动消息)；纯系统注入返回空串。"""
    raw = (raw or "").replace("\r\n", "\n")
    # 先剥掉 system-reminder 再找 <user_query>：提示词示例里本身可能带 "<user_query>" 字样，
    # 直接对原文做正则会把示例的尾巴和真正的提问粘在一起（实测 WorkBuddy 文档型会话踩坑）。
    stripped = strip_injections(raw)
    uqs = USER_QUERY_RE.findall(stripped)
    if uqs:
        text = uqs[-1].strip()
        return clean_common(text)[0], False
    body = USER_QUERY_RE.sub("", stripped).strip()
    if not body:
        return "", True
    if SKIP_USER_RE.search(raw.strip()[:400]) or SKIP_USER_RE.search(body[:400]):
        return "", True
    tm = TEAMMATE_RE.search(body)
    if tm:
        return clean_common(tm.group(1).strip())[0], False
    return clean_common(body)[0], False


def truncate(text: str, limit: int, label: str = "") -> str:
    if limit <= 0 or len(text) <= limit:
        return text
    note = f"\n…[{label or '内容'}已截断 {len(text) - limit} 字，原文 {len(text)} 字]"
    return text[:limit] + note


def blocks_to_text(content) -> str:
    if content is None:
        return ""
    if isinstance(content, str):
        return content
    if isinstance(content, dict):
        t = content.get("type")
        if t in ("output_text", "input_text", "text", "reasoning_text", "summary_text"):
            return str(content.get("text") or content.get("content") or "")
        if t in ("input_image", "image", "image_url"):
            return "[图片]"
        if "text" in content and isinstance(content["text"], str):
            return content["text"]
        return ""
    if isinstance(content, list):
        parts = []
        for b in content:
            s = blocks_to_text(b)
            if s:
                parts.append(s)
        return "\n".join(parts)
    return str(content)


def output_to_text(out) -> str:
    """WorkBuddy function_call_result.output 的多种形态 → 文本。"""
    if out is None:
        return ""
    if isinstance(out, str):
        return out
    if isinstance(out, dict):
        if "text" in out and isinstance(out["text"], str):
            return out["text"]
        if "content" in out:
            return blocks_to_text(out["content"]) if not isinstance(out["content"], str) else out["content"]
        if "output" in out:
            return output_to_text(out["output"])
        if "stdout" in out or "stderr" in out:
            return "\n".join(str(out.get(k) or "") for k in ("stdout", "stderr")).strip()
        return json.dumps(out, ensure_ascii=False)[:2000]
    if isinstance(out, list):
        return "\n".join(output_to_text(x) for x in out if x is not None)
    return str(out)


def parse_args(raw):
    if isinstance(raw, (dict, list)):
        return raw
    if not isinstance(raw, str):
        return raw
    s = raw.strip()
    if not s:
        return {}
    try:
        return json.loads(s)
    except Exception:
        return raw


def sanitize_tool_args(name: str, raw_args, max_chars: int):
    parsed = parse_args(raw_args)
    s = json.dumps(parsed, ensure_ascii=False) if isinstance(parsed, (dict, list)) else str(parsed)
    s, _ = clean_common(s)
    if max_chars > 0 and len(s) > max_chars:
        s = s[:max_chars] + f"…[{len(s) - max_chars} 字已截断]"
        return s
    if isinstance(parsed, (dict, list)):
        # 字符串被脱敏/截断过就退回字符串，避免与对象不一致
        try:
            if json.loads(s) == parsed:
                return parsed
        except Exception:
            pass
    return s


# ---------- 通用轨迹构造 ----------


class Conv:
    """按时间顺序累积一条会话的标准化消息。"""

    def __init__(self):
        self.messages: list[dict] = []
        self.call_names: dict[str, str] = {}
        self.secret_hits = 0

    def add_user(self, raw_text: str) -> bool:
        text, is_auto = extract_user_text(raw_text)
        if is_auto or not text.strip():
            return False
        self.messages.append({"role": "user", "content": truncate(text, 60000, "用户消息")})
        return True

    def add_assistant_text(self, text: str, *, status: str = "") -> None:
        text, hits = clean_common(text or "")
        self.secret_hits += hits
        text = text.strip()
        if not text:
            return
        # 紧挨着的两条 assistant 纯文本合并，避免碎片化
        if self.messages and self.messages[-1].get("role") == "assistant" and not self.messages[-1].get("tool_calls"):
            self.messages[-1]["content"] = (self.messages[-1]["content"] + "\n" + text).strip()
            if status:
                self.messages[-1].setdefault("status", status)
            return
        m = {"role": "assistant", "content": truncate(text, 60000, "回复")}
        if status and status not in ("completed", "complete"):
            m["status"] = status
        self.messages.append(m)

    def add_tool_call(self, call_id: str, name: str, raw_args, max_args_chars: int = 4000) -> None:
        name = name or "unknown"
        cid = call_id or hashlib.sha1(f"{name}:{raw_args}".encode("utf-8", "ignore")).hexdigest()[:16]
        self.call_names[cid] = name
        args = sanitize_tool_args(name, raw_args, max_args_chars)
        tc = {"id": cid, "name": name, "arguments": args}
        # 追加到当前 assistant 回合（若最后一条是 assistant）；否则新起一条工具调用消息
        if self.messages and self.messages[-1].get("role") == "assistant":
            self.messages[-1].setdefault("tool_calls", []).append(tc)
        else:
            self.messages.append({"role": "assistant", "content": "", "tool_calls": [tc]})

    def add_tool_result(self, call_id: str, name: str, raw_out, max_chars: int = 8000) -> None:
        text = output_to_text(raw_out)
        text, hits = clean_common(text)
        self.secret_hits += hits
        text = text.strip()
        if not text:
            text = "(空输出)"
        cid = call_id or ""
        name = name or self.call_names.get(cid, "unknown")
        self.messages.append({
            "role": "tool",
            "tool_call_id": cid,
            "name": name,
            "content": truncate(text, max_chars, "工具输出"),
        })

    def finish(self) -> list[dict]:
        # 去掉首尾空壳，合并连续 user（保留空行）
        msgs = [m for m in self.messages if m.get("role") != "assistant" or m.get("content", "").strip() or m.get("tool_calls")]
        return msgs


def conv_stats(messages: list[dict]) -> dict:
    return {
        "user_turns": sum(1 for m in messages if m.get("role") == "user"),
        "assistant_messages": sum(1 for m in messages if m.get("role") == "assistant"),
        "tool_calls": sum(len(m.get("tool_calls") or []) for m in messages if m.get("role") == "assistant"),
        "tool_results": sum(1 for m in messages if m.get("role") == "tool"),
        "chars": sum(len(m.get("content") or "") + len(json.dumps(m.get("tool_calls") or [], ensure_ascii=False)) for m in messages),
        "has_tool_use": any(m.get("tool_calls") for m in messages),
    }


def content_hash(messages: list[dict]) -> str:
    h = hashlib.sha1()
    for m in messages:
        h.update((m.get("role") or "").encode())
        h.update((m.get("content") or "").encode("utf-8", "ignore"))
        if m.get("tool_calls"):
            h.update(json.dumps(m["tool_calls"], ensure_ascii=False, sort_keys=True).encode("utf-8", "ignore"))
        if m.get("role") == "tool":
            h.update((m.get("name") or "").encode())
    return h.hexdigest()


# ---------- WorkBuddy / WorkFlow jsonl ----------


def parse_jsonl_conversation(path: Path, source: str) -> tuple[dict | None, dict]:
    conv = Conv()
    session_id = ""
    cwd = ""
    model = ""
    title = ""
    ts_first = None
    ts_last = None
    n_records = 0
    n_bad = 0
    skipped_lines = 0
    func_names: dict[str, str] = {}
    try:
        fh = open(path, "r", encoding="utf-8", errors="replace")
    except Exception as e:
        return None, {"error": str(e)}
    with fh:
        for line in fh:
            line = line.strip()
            if not line:
                continue
            n_records += 1
            try:
                o = json.loads(line)
            except Exception:
                n_bad += 1
                continue
            if not isinstance(o, dict):
                continue
            t = o.get("type")
            ts = o.get("timestamp")
            if isinstance(ts, (int, float)):
                ts_first = ts if ts_first is None else min(ts_first, ts)
                ts_last = ts if ts_last is None else max(ts_last, ts)
            if o.get("sessionId") and not session_id:
                session_id = str(o["sessionId"])
            if o.get("cwd") and not cwd:
                cwd = str(o["cwd"])
            pd = o.get("providerData") if isinstance(o.get("providerData"), dict) else {}
            if pd.get("model") and not model:
                model = str(pd["model"])

            if t == "message":
                role = o.get("role")
                content = o.get("content")
                raw_text = blocks_to_text(content)
                if role == "user":
                    if raw_text:
                        conv.add_user(raw_text)
                elif role == "assistant":
                    # 跳过额度/接口报错这类「假回复」与空回复（不能拿去当 SFT 目标）
                    status = str(o.get("status") or "")
                    if pd.get("skipRun") or pd.get("error") is not None:
                        skipped_lines += 1
                        continue
                    if raw_text.strip():
                        if status == "incomplete" and ERROR_TEXT_RE.search(raw_text[:400]) and len(raw_text) < 1500:
                            skipped_lines += 1
                            continue
                        conv.add_assistant_text(raw_text, status=status)
                elif role == "system":
                    continue
            elif t == "function_call":
                name = str(o.get("name") or "unknown")
                cid = str(o.get("callId") or o.get("id") or "")
                func_names[cid] = name
                conv.add_tool_call(cid, name, o.get("arguments"))
            elif t == "function_call_result":
                cid = str(o.get("callId") or "")
                name = str(o.get("name") or func_names.get(cid, "unknown"))
                out = o.get("output")
                if out is None:
                    out = o.get("content")
                if out is None:
                    tr = pd.get("toolResult") if isinstance(pd, dict) else None
                    if isinstance(tr, dict):
                        out = tr.get("content")
                    elif tr is not None:
                        out = tr
                conv.add_tool_result(cid, name, out)
            elif t == "reasoning":
                # 内部推理不进入 SFT 主轨迹，避免把隐藏思维链当训练目标
                continue
            elif t in ("file-history-snapshot", "session-meta", "credit-usage", "context-usage",
                       "acp-terminal-state", "ai-title", "turn-metrics", "model-usage"):
                continue
            elif t == "error":
                skipped_lines += 1
            else:
                # 其它未知记录忽略
                continue

    msgs = conv.finish()
    if not any(m.get("role") == "user" for m in msgs) or not any(
        m.get("role") == "assistant" and (m.get("content") or "").strip() for m in msgs
    ):
        return None, {"empty": True, "records": n_records, "bad": n_bad}
    if not session_id:
        session_id = path.stem
    channel = "subagent" if ("subagents" in path.parts or path.name.startswith("agent-")) else "main"
    rec = {
        "source": source,
        "session_id": session_id,
        "title": title,
        "created_at": now_iso(ts_first),
        "updated_at": now_iso(ts_last),
        "cwd": cwd,
        "model": model,
        "channel": channel,
        "messages": msgs,
        "secret_hits": conv.secret_hits,
        "record": {"file": str(path), "records_seen": n_records, "bad_lines": n_bad},
    }
    return rec, {"records": n_records, "bad": n_bad}


# ---------- Real SQLite ----------


def parse_real_db(db_path: Path) -> tuple[list[dict], dict]:
    out = []
    stats = {"sessions": 0, "messages": 0, "skipped": 0}
    if not db_path.exists():
        return out, {"error": f"db not found: {db_path}"}
    conn = sqlite3.connect(f"file:{db_path.as_posix()}?mode=ro", uri=True)
    conn.row_factory = sqlite3.Row
    try:
        sessions = conn.execute(
            "SELECT id, title, status, model, workspace, created_at, updated_at FROM sessions ORDER BY created_at"
        ).fetchall()
    except Exception as e:
        return out, {"error": str(e)}
    stats["sessions"] = len(sessions)
    for s in sessions:
        sid = s["id"]
        conv = Conv()
        rows = conn.execute(
            "SELECT rowid, role, content, item_json, created_at FROM messages WHERE session_id=? ORDER BY created_at, rowid",
            (sid,),
        ).fetchall()
        names: dict[str, str] = {}
        for r in rows:
            stats["messages"] += 1
            role = (r["role"] or "").strip()
            item = None
            if r["item_json"]:
                try:
                    item = json.loads(r["item_json"])
                except Exception:
                    item = None
            if role == "user":
                raw = blocks_to_text((item or {}).get("content")) if item else (r["content"] or "")
                if not raw:
                    raw = r["content"] or ""
                conv.add_user(raw)
            elif role == "assistant":
                if item:
                    txt = blocks_to_text(item.get("content"))
                    if txt.strip():
                        conv.add_assistant_text(txt)
                    for tc in item.get("tool_calls") or []:
                        if not isinstance(tc, dict):
                            continue
                        cid = str(tc.get("call_id") or tc.get("id") or "")
                        name = str(tc.get("name") or "unknown")
                        if cid:
                            names[cid] = name
                        conv.add_tool_call(cid, name, tc.get("arguments"))
                else:
                    if (r["content"] or "").strip():
                        conv.add_assistant_text(r["content"])
            elif role == "tool":
                if item and item.get("type") == "function_call_output":
                    cid = str(item.get("call_id") or "")
                    conv.add_tool_result(cid, names.get(cid, "unknown"), item.get("output"))
                else:
                    conv.add_tool_result("", "unknown", r["content"] or "")
            elif role == "reasoning":
                continue
            else:
                stats["skipped"] += 1
        msgs = conv.finish()
        if not any(m.get("role") == "user" for m in msgs):
            continue
        if not any(m.get("role") == "assistant" and (m.get("content") or "").strip() for m in msgs):
            continue
        out.append({
            "source": "real",
            "session_id": sid,
            "title": s["title"] or "",
            "created_at": s["created_at"] or "",
            "updated_at": s["updated_at"] or "",
            "cwd": s["workspace"] or "",
            "model": s["model"] or "",
            "channel": "main",
            "status": s["status"] or "",
            "messages": msgs,
            "secret_hits": conv.secret_hits,
            "record": {"file": str(db_path), "table": "messages"},
        })
    conn.close()
    return out, stats


# ---------- 样本抽取 ----------


def split_conversation(rec: dict, max_chars: int) -> list[dict]:
    """把超长会话按用户回合切窗，每窗保持在 max_chars 内（至少含一个 user）。"""
    msgs = rec["messages"]
    if max_chars <= 0:
        return [{**rec, "id": f"{rec['source']}:{rec['session_id']}"}]
    chunks: list[list[dict]] = []
    cur: list[dict] = []
    cur_len = 0
    for m in msgs:
        m_len = len(m.get("content") or "") + len(json.dumps(m.get("tool_calls") or [], ensure_ascii=False))
        if cur and m.get("role") == "user" and cur_len + m_len > max_chars:
            chunks.append(cur)
            cur = []
            cur_len = 0
        cur.append(m)
        cur_len += m_len
    if cur:
        chunks.append(cur)
    out = []
    for i, ch in enumerate(chunks, 1):
        out.append({
            **rec,
            "id": f"{rec['source']}:{rec['session_id']}" + (f":part{i}" if len(chunks) > 1 else ""),
            "messages": ch,
            "part": i if len(chunks) > 1 else 0,
            "parts": len(chunks) if len(chunks) > 1 else 0,
        })
    return out


def extract_turns(messages: list[dict]) -> list[dict]:
    """按 user 消息切回合；返回 [{prompt, response, tool_calls, assistant_msgs}]。"""
    turns = []
    cur = None
    for m in messages:
        role = m.get("role")
        if role == "user":
            if cur:
                turns.append(cur)
            cur = {"prompt": m.get("content") or "", "response": "", "tool_calls": 0, "assistant_msgs": 0}
        elif cur is not None:
            if role == "assistant":
                cur["assistant_msgs"] += 1
                cur["tool_calls"] += len(m.get("tool_calls") or [])
                txt = (m.get("content") or "").strip()
                if txt:
                    cur["response"] = txt  # 取回合内最后一段非空 assistant 文本
            elif role == "tool":
                continue
    if cur:
        turns.append(cur)
    return turns


def build_pairs(rec: dict) -> tuple[list[dict], list[dict]]:
    pairs = []
    corr = []
    turns = extract_turns(rec["messages"])
    prev = None
    for i, t in enumerate(turns):
        prompt = (t["prompt"] or "").strip()
        resp = (t["response"] or "").strip()
        if prompt and resp and len(resp) >= 6 and not ERROR_TEXT_RE.fullmatch(resp[:80]):
            pairs.append({
                "id": f"{rec['id']}:turn{i + 1}",
                "source": rec["source"],
                "session_id": rec["session_id"],
                "created_at": rec.get("created_at", ""),
                "prompt": prompt,
                "response": resp,
                "tool_calls": t["tool_calls"],
            })
        # 纠错候选：上一条回答之后，用户发出明显的纠正/不满，并且本条有改后答复
        if prev and prompt and resp and len(prompt) <= 500 and CORRECTION_RE.search(prompt):
            if prev.get("response") and prev["response"].strip() != resp:
                corr.append({
                    "id": f"{rec['id']}:corr{i + 1}",
                    "source": rec["source"],
                    "session_id": rec["session_id"],
                    "created_at": rec.get("created_at", ""),
                    "prompt_before": prev["prompt"],
                    "rejected": prev["response"],
                    "feedback": prompt,
                    "chosen": resp,
                })
        prev = t
    return pairs, corr


# ---------- 分片写入 ----------


class ShardWriter:
    def __init__(self, out_dir: Path, prefix: str, shard_bytes: int):
        self.dir = out_dir
        self.dir.mkdir(parents=True, exist_ok=True)
        self.prefix = prefix
        self.shard_bytes = max(1, shard_bytes)
        self.fh = None
        self.path: Path | None = None
        self.bytes = 0
        self.records = 0
        self.total_records = 0
        self.total_bytes = 0
        self.index = 0
        self.shards: list[dict] = []
        self._rotate()

    def _rotate(self):
        if self.fh:
            self.fh.close()
            self.shards.append({"file": self.path.name, "records": self.records, "bytes": self.bytes})
        self.index += 1
        self.path = self.dir / f"{self.prefix}-{self.index:05d}.jsonl"
        self.fh = open(self.path, "w", encoding="utf-8")
        self.bytes = 0
        self.records = 0

    def write(self, obj: dict):
        line = json.dumps(obj, ensure_ascii=False, separators=(",", ":")) + "\n"
        b = len(line.encode("utf-8"))
        if self.records > 0 and self.bytes + b > self.shard_bytes:
            self._rotate()
        self.fh.write(line)
        self.bytes += b
        self.records += 1
        self.total_records += 1
        self.total_bytes += b

    def close(self):
        if self.fh:
            self.fh.close()
            self.fh = None
            if self.records > 0:
                self.shards.append({"file": self.path.name, "records": self.records, "bytes": self.bytes})
            elif self.path and self.path.exists() and self.records == 0:
                try:
                    self.path.unlink()
                except Exception:
                    pass


def iter_jsonl_files(root: Path) -> list[Path]:
    if not root.exists():
        return []
    return sorted(p for p in root.rglob("*.jsonl") if p.is_file())


def main():
    ap = argparse.ArgumentParser(description="Real 行为数据采集器")
    ap.add_argument("--out", default="D:/RealData/datasets/real-behavior/v1")
    ap.add_argument("--real-db", default="D:/RealData/db/real.db")
    ap.add_argument("--workbuddy-root", action="append", default=None,
                    help="可重复；默认采集 WorkBuddy 与 WorkFlow 两处")
    ap.add_argument("--max-record-chars", type=int, default=120_000, help="单条轨迹上限（超了按回合切窗）")
    ap.add_argument("--max-tool-chars", type=int, default=8_000)
    ap.add_argument("--max-tool-args-chars", type=int, default=4_000)
    ap.add_argument("--shard-mb", type=float, default=128.0)
    ap.add_argument("--force", action="store_true", help="输出目录已有内容也继续写入")
    ap.add_argument("--limit-files", type=int, default=0, help="调试：每个源最多处理多少个 jsonl")
    ap.add_argument("--skip-workbuddy", action="store_true")
    ap.add_argument("--skip-real", action="store_true")
    args = ap.parse_args()

    out_dir = Path(args.out)
    if out_dir.exists() and any(out_dir.iterdir()) and not args.force:
        print(f"[collect] 输出目录非空：{out_dir}（加 --force 覆盖/续写）", file=sys.stderr)
        sys.exit(2)
    out_dir.mkdir(parents=True, exist_ok=True)
    shard_bytes = int(args.shard_mb * 1024 * 1024)

    roots: list[Path]
    if args.workbuddy_root:
        roots = [Path(p) for p in args.workbuddy_root]
    else:
        roots = [
            Path("C:/Users/Administrator/.workbuddy/projects"),
            Path("D:/WorkFlow/projects"),
        ]

    conv_writer = ShardWriter(out_dir / "conversations", "conversations", shard_bytes)
    pair_writer = ShardWriter(out_dir / "sft_pairs", "sft", max(8 * 1024 * 1024, shard_bytes // 8))
    corr_writer = ShardWriter(out_dir / "corrections", "corrections", max(8 * 1024 * 1024, shard_bytes // 8))

    seen_hashes: set[str] = set()
    stats = {
        "started_at": datetime.now(timezone.utc).isoformat(),
        "sources": {},
        "totals": collections.Counter(),
        "tool_names": collections.Counter(),
        "secret_hits": 0,
        "duplicates": 0,
        "empty_or_skipped": 0,
        "date_min": "",
        "date_max": "",
    }
    global_ts = [None, None]

    def emit_source(source: str, records: list[dict], file_stats: dict):
        ss = stats["sources"].setdefault(source, {
            "files": 0, "bytes": 0, "sessions": 0, "conversations_emitted": 0,
            "sft_pairs": 0, "corrections": 0, "records_seen": 0, "bad_lines": 0,
            "messages": 0, "user_turns": 0, "assistant_messages": 0,
            "tool_calls": 0, "tool_results": 0, "chars": 0, "empty_or_skipped": 0,
        })
        for rec in records:
            msgs = rec["messages"]
            h = content_hash(msgs)
            if h in seen_hashes:
                stats["duplicates"] += 1
                stats["totals"]["duplicates"] += 1
                continue
            seen_hashes.add(h)
            rec = {**rec, "id": f"{rec['source']}:{rec['session_id']}:{h[:10]}"}
            st = conv_stats(msgs)
            chunks = split_conversation(rec, args.max_record_chars)
            for ch in chunks:
                ch["stats"] = conv_stats(ch["messages"])
                ch["hash"] = content_hash(ch["messages"])
                conv_writer.write(ch)
            pairs, corr = build_pairs(rec)
            for p in pairs:
                pair_writer.write(p)
            for c in corr:
                corr_writer.write(c)
            ss["sessions"] += 1
            ss["conversations_emitted"] += len(chunks)
            ss["sft_pairs"] += len(pairs)
            ss["corrections"] += len(corr)
            ss["messages"] += st["user_turns"] + st["assistant_messages"] + st["tool_results"]
            ss["user_turns"] += st["user_turns"]
            ss["assistant_messages"] += st["assistant_messages"]
            ss["tool_calls"] += st["tool_calls"]
            ss["tool_results"] += st["tool_results"]
            ss["chars"] += st["chars"]
            stats["secret_hits"] += rec.get("secret_hits", 0)
            for m in msgs:
                for tc in m.get("tool_calls") or []:
                    stats["tool_names"][tc.get("name") or "unknown"] += 1
            # 时间范围
            for key in ("created_at", "updated_at"):
                v = rec.get(key) or ""
                if v:
                    if not stats["date_min"] or v < stats["date_min"]:
                        stats["date_min"] = v
                    if not stats["date_max"] or v > stats["date_max"]:
                        stats["date_max"] = v
                    try:
                        ts_val = datetime.fromisoformat(v.replace("Z", "+00:00")).timestamp()
                        global_ts[0] = ts_val if global_ts[0] is None else min(global_ts[0], ts_val)
                        global_ts[1] = ts_val if global_ts[1] is None else max(global_ts[1], ts_val)
                    except Exception:
                        pass
        for k in ("files", "bytes", "records_seen", "bad_lines", "empty_or_skipped"):
            ss[k] += file_stats.get(k, 0)

    # 1) WorkBuddy / WorkFlow
    if not args.skip_workbuddy:
        file_list: list[tuple[str, Path]] = []
        for idx, root in enumerate(roots):
            source = "workbuddy" if ".workbuddy" in str(root).replace("\\", "/") else "workflow"
            if root == Path("D:/WorkFlow/projects"):
                source = "workflow"
            files = iter_jsonl_files(root)
            if args.limit_files:
                files = files[: args.limit_files]
            for f in files:
                file_list.append((source, f))
            stats["sources"].setdefault(source, {
                "files": 0, "bytes": 0, "sessions": 0, "conversations_emitted": 0,
                "sft_pairs": 0, "corrections": 0, "records_seen": 0, "bad_lines": 0,
                "messages": 0, "user_turns": 0, "assistant_messages": 0,
                "tool_calls": 0, "tool_results": 0, "chars": 0, "empty_or_skipped": 0,
            })
        t0 = time.time()
        by_source: dict[str, list[tuple[Path, dict]]] = collections.defaultdict(list)
        for i, (source, path) in enumerate(file_list, 1):
            try:
                size = path.stat().st_size
            except Exception:
                size = 0
            rec, fstat = parse_jsonl_conversation(path, source)
            fs = {"files": 1, "bytes": size, "records_seen": fstat.get("records", 0),
                  "bad_lines": fstat.get("bad", 0), "empty_or_skipped": 0}
            if rec is None:
                fs["empty_or_skipped"] = 1
                stats["empty_or_skipped"] += 1
                stats["totals"]["empty_or_skipped"] += 1
                by_source[source].append((path, {"rec": None, "fs": fs}))
            else:
                by_source[source].append((path, {"rec": rec, "fs": fs}))
            if i % 100 == 0 or i == len(file_list):
                print(f"[collect] {source} parsed {i}/{len(file_list)} ({time.time() - t0:.1f}s)", flush=True)
        for source, items in by_source.items():
            for path, item in items:
                if item["rec"] is not None:
                    emit_source(source, [item["rec"]], item["fs"])
                else:
                    ss = stats["sources"][source]
                    ss["files"] += 1
                    ss["empty_or_skipped"] += 1
        # 修正 per-source 文件统计（emit_source 里只传了部分字段）
        # 上面每次 emit_source 传 files=1 已累计，bytes 也累计；此处无需额外处理

    # 2) Real SQLite
    if not args.skip_real:
        t0 = time.time()
        recs, rst = parse_real_db(Path(args.real_db))
        stats["sources"].setdefault("real", {
            "files": 0, "bytes": 0, "sessions": 0, "conversations_emitted": 0,
            "sft_pairs": 0, "corrections": 0, "records_seen": 0, "bad_lines": 0,
            "messages": 0, "user_turns": 0, "assistant_messages": 0,
            "tool_calls": 0, "tool_results": 0, "chars": 0, "empty_or_skipped": 0,
        })
        try:
            stats["sources"]["real"]["bytes"] = Path(args.real_db).stat().st_size
        except Exception:
            pass
        emit_source("real", recs, {"files": 1, "bytes": stats["sources"]["real"]["bytes"]})
        if "error" in rst:
            stats["sources"]["real"]["error"] = rst["error"]
        print(f"[collect] real parsed sessions={len(recs)} ({time.time() - t0:.1f}s)", flush=True)

    conv_writer.close()
    pair_writer.close()
    corr_writer.close()

    stats["finished_at"] = datetime.now(timezone.utc).isoformat()
    stats["totals"].update({
        "sessions": sum(s["sessions"] for s in stats["sources"].values()),
        "conversations": conv_writer.total_records,
        "conversation_bytes": conv_writer.total_bytes,
        "sft_pairs": pair_writer.total_records,
        "sft_bytes": pair_writer.total_bytes,
        "corrections": corr_writer.total_records,
        "corrections_bytes": corr_writer.total_bytes,
        "messages": sum(s["messages"] for s in stats["sources"].values()),
        "user_turns": sum(s["user_turns"] for s in stats["sources"].values()),
        "assistant_messages": sum(s["assistant_messages"] for s in stats["sources"].values()),
        "tool_calls": sum(s["tool_calls"] for s in stats["sources"].values()),
        "tool_results": sum(s["tool_results"] for s in stats["sources"].values()),
    })
    stats["totals"] = dict(stats["totals"])
    stats["tool_names"] = dict(stats["tool_names"].most_common(40))
    stats["date_range"] = {"min": stats.pop("date_min", ""), "max": stats.pop("date_max", "")}

    manifest = {
        "name": "real-behavior",
        "version": 1,
        "created_at": stats["finished_at"],
        "out": str(out_dir),
        "params": {
            "real_db": args.real_db,
            "roots": [str(r) for r in roots],
            "max_record_chars": args.max_record_chars,
            "max_tool_chars": args.max_tool_chars,
            "max_tool_args_chars": args.max_tool_args_chars,
            "shard_bytes": shard_bytes,
        },
        "stats": stats,
        "shards": {
            "conversations": conv_writer.shards,
            "sft_pairs": pair_writer.shards,
            "corrections": corr_writer.shards,
        },
    }
    (out_dir / "manifest.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf-8")
    (out_dir / "stats.json").write_text(json.dumps(stats, ensure_ascii=False, indent=2), encoding="utf-8")

    # report.md
    lines = []
    lines.append("# Real 行为数据集报告\n")
    lines.append(f"- 生成时间：{stats['finished_at']}")
    lines.append(f"- 输出目录：`{out_dir}`")
    lines.append(f"- 时间范围：{stats['date_range']['min']} ~ {stats['date_range']['max']}")
    lines.append(f"- 原始来源：{', '.join(stats['sources'].keys())}\n")
    lines.append("## 总览\n")
    t = stats["totals"]
    lines.append(f"- 会话（去重后）：{t.get('sessions', 0)}")
    lines.append(f"- 轨迹分片记录：{t.get('conversations', 0)} 条，共 {t.get('conversation_bytes', 0) / 1e6:.1f} MB")
    lines.append(f"- 纯文本 SFT 对：{t.get('sft_pairs', 0)} 条，共 {t.get('sft_bytes', 0) / 1e6:.1f} MB")
    lines.append(f"- 纠错候选偏好对：{t.get('corrections', 0)} 条，共 {t.get('corrections_bytes', 0) / 1e6:.1f} MB")
    lines.append(f"- 用户回合：{t.get('user_turns', 0)}，助手消息：{t.get('assistant_messages', 0)}，工具调用：{t.get('tool_calls', 0)}，工具结果：{t.get('tool_results', 0)}")
    lines.append(f"- 重复会话跳过：{stats['duplicates']}，空/无效跳过：{stats['empty_or_skipped']}，敏感串脱敏命中：{stats['secret_hits']}\n")
    lines.append("## 分来源\n")
    lines.append("| 来源 | 文件 | 会话 | 轨迹记录 | 用户回合 | 助手消息 | 工具调用 | SFT 对 | 纠错对 |")
    lines.append("|---|---:|---:|---:|---:|---:|---:|---:|---:|")
    for name, s in stats["sources"].items():
        lines.append(f"| {name} | {s['files']} | {s['sessions']} | {s['conversations_emitted']} | {s['user_turns']} | {s['assistant_messages']} | {s['tool_calls']} | {s['sft_pairs']} | {s['corrections']} |")
    lines.append("\n## 工具调用 Top 20\n")
    for name, n in list(stats["tool_names"].items())[:20]:
        lines.append(f"- `{name}`：{n}")
    lines.append("\n## 分片文件\n")
    for kind, shards in manifest["shards"].items():
        lines.append(f"### {kind} ({len(shards)} 个)\n")
        for sh in shards:
            lines.append(f"- `{kind}/{sh['file']}`：{sh['records']} 条，{sh['bytes']/1e6:.1f} MB")
    (out_dir / "report.md").write_text("\n".join(lines) + "\n", encoding="utf-8")

    print("[collect] DONE")
    print(json.dumps({
        "out": str(out_dir),
        "totals": stats["totals"],
        "sources": {k: {kk: vv for kk, vv in v.items()} for k, v in stats["sources"].items()},
    }, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
