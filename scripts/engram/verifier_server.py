import os
os.environ.setdefault('USE_HUB_KERNELS', 'NO')
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

os.environ.setdefault('HF_ENDPOINT', 'https://hf-mirror.com')

import torch
from transformers import AutoModelForCausalLM, AutoTokenizer
from peft import PeftModel

BASE = 'Qwen/Qwen2.5-0.5B-Instruct'
ADAPTER = r'D:\RealData\posttrain\verifier-lora'
PORT = int(os.environ.get('REAL_VERIFIER_PORT', '8091'))

print('loading verifier adapter...', flush=True)
tok = AutoTokenizer.from_pretrained(ADAPTER)
base = AutoModelForCausalLM.from_pretrained(
    BASE, dtype=torch.float16 if torch.cuda.is_available() else torch.float32,
)
model = PeftModel.from_pretrained(base, ADAPTER)
model.to('cuda' if torch.cuda.is_available() else 'cpu')
model.eval()
print('verifier ready on', PORT, flush=True)


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_POST(self):
        if self.path != '/verify':
            self.send_response(404)
            self.end_headers()
            return
        n = int(self.headers.get('Content-Length', '0'))
        try:
            req = json.loads(self.rfile.read(n) or b'{}')
            goal = str(req.get('goal', ''))[:400]
            scenario = str(req.get('scenario', 'general'))[:40]
            evidence = str(req.get('evidence', ''))[:1200]
            prompt = (
                '你是本地辅助验证器。给定任务、场景和证据，输出严格 JSON：'
                '{"verdict":"ship|needs_work|blocking","rubric_ids":["..."],"reason":"一句话"}。'
                '只认证据里明确出现的事实；没有证据就判 pending/blocking，不要脑补。'
                f'\n\n任务：{goal}\n场景：{scenario}\n证据：{evidence}\n\n答案：'
            )
            ids = tok(prompt, return_tensors='pt').to(model.device)
            with torch.no_grad():
                out = model.generate(**ids, max_new_tokens=120, do_sample=False, pad_token_id=tok.eos_token_id)
            text = tok.decode(out[0][ids['input_ids'].shape[1]:], skip_special_tokens=True).strip()
            try:
                s, e = text.find('{'), text.rfind('}')
                obj = json.loads(text[s:e + 1]) if s >= 0 and e > s else {'verdict': 'blocking', 'rubric_ids': [], 'reason': text[:90]}
            except Exception:
                obj = {'verdict': 'blocking', 'rubric_ids': [], 'reason': text[:90]}
            body = json.dumps(obj, ensure_ascii=False).encode('utf-8')
            self.send_response(200)
            self.send_header('Content-Type', 'application/json; charset=utf-8')
            self.send_header('Content-Length', str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        except Exception as ex:
            body = json.dumps({'error': str(ex)}, ensure_ascii=False).encode('utf-8')
            self.send_response(500)
            self.send_header('Content-Length', str(len(body)))
            self.end_headers()
            self.wfile.write(body)


ThreadingHTTPServer(('127.0.0.1', PORT), H).serve_forever()
