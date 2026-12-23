@echo off
setlocal
set "USE_HUB_KERNELS=NO"
set "HF_ENDPOINT=https://hf-mirror.com"
set "PY=D:\tools\python311\python.exe"
if not exist "%PY%" set "PY=python"
echo Starting local verifier (Qwen2.5-0.5B + LoRA) on 127.0.0.1:8091 ...
"%PY%" "D:\real\scripts\engram\verifier_server.py"
pause
