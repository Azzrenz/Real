@echo off
setlocal
title Real - Build and Run

rem ============================================================
rem  Real: one-click build and run
rem
rem  Prerequisites: Node.js 18+ and Rust 1.75+.
rem  Node is auto-detected in this order: REAL_NODE_HOME, a copy under
rem  .toolchain\node next to this script, ..\tools\node-v26.5.0-win-x64
rem  (relative to this script, so a drive-letter change is harmless),
rem  D:\tools\node-v26.5.0-win-x64, then PATH. Set REAL_NODE_HOME if you
rem  keep Node somewhere else.
rem  Everything else is automatic -- frontend dependencies are
rem  installed on first run, server\.env is seeded from the
rem  template, then the backend and the desktop shell start.
rem
rem  FIRST RUN TAKES SEVERAL MINUTES. cargo compiles the whole
rem  backend, then Tauri compiles the desktop shell. That is the
rem  compiler working, not a hang -- let it finish.
rem ============================================================

echo ============================================
echo   Real - Build and Run
echo ============================================

echo [1/5] Checking toolchain...
rem ---- Node.js: relative path beats absolute path ----------------
rem %~dp0 = this .bat's own folder, NOT the current directory.
rem Resolve order: env override > project-local > sibling tools folder
rem (relative) > old absolute fallback > PATH. The winning folder is
rem prepended to PATH so npm / npx come from the very same Node.
set "NODE_HOME="
if defined REAL_NODE_HOME if exist "%REAL_NODE_HOME%\node.exe" set "NODE_HOME=%REAL_NODE_HOME%"
if not defined NODE_HOME if exist "%~dp0.toolchain\node\node.exe" set "NODE_HOME=%~dp0.toolchain\node"
if not defined NODE_HOME if exist "%~dp0..\tools\node-v26.5.0-win-x64\node.exe" set "NODE_HOME=%~dp0..\tools\node-v26.5.0-win-x64"
if not defined NODE_HOME if exist "D:\tools\node-v26.5.0-win-x64\node.exe" set "NODE_HOME=D:\tools\node-v26.5.0-win-x64"
if defined NODE_HOME (
    set "PATH=%NODE_HOME%;%PATH%"
    echo        node: %NODE_HOME%\node.exe
) else (
    where node >nul 2>nul
    if errorlevel 1 goto no_node
)
node --version
if errorlevel 1 goto no_node
where npm >nul 2>nul
if errorlevel 1 goto no_node

rem ---- Rust / cargo: same idea, only as a fallback ---------------
rem cargo.exe here is a rustup shim. It needs RUSTUP_HOME / CARGO_HOME
rem pointing at the SAME portable tree, otherwise rustup looks in
rem %USERPROFILE%\.rustup, finds no default toolchain, and dies with
rem "could not choose a version of cargo to run".
rem
rem IMPORTANT: the complete toolchain is under ..\tools\toolchains
rem (cargo + rustc + rust-std + manifests). ..\tools\rustup\toolchains
rem only holds a partial cargo+clippy install; using it as RUSTUP_HOME
rem gives "Missing manifest in toolchain ...". So RUSTUP_HOME must be
rem ..\tools, not ..\tools\rustup.
where cargo >nul 2>nul
if not errorlevel 1 goto cargo_ready
if not defined RUSTUP_TOOLCHAIN set "RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-msvc"
if exist "%~dp0..\tools\cargo\bin\cargo.exe" (
    set "RUSTUP_HOME=%~dp0..\tools"
    set "CARGO_HOME=%~dp0..\tools\cargo"
    set "PATH=%~dp0..\tools\cargo\bin;%PATH%"
    echo        cargo: %~dp0..\tools\cargo\bin\cargo.exe
    goto cargo_found
)
if exist "D:\tools\cargo\bin\cargo.exe" (
    set "RUSTUP_HOME=D:\tools"
    set "CARGO_HOME=D:\tools\cargo"
    set "PATH=D:\tools\cargo\bin;%PATH%"
    echo        cargo: D:\tools\cargo\bin\cargo.exe
    goto cargo_found
)
:cargo_found
where cargo >nul 2>nul
if errorlevel 1 goto no_cargo
:cargo_ready
cargo --version
rustc --version

echo [2/5] Preparing configuration...
if exist "%~dp0server\.env" goto env_ready
copy /y "%~dp0server\.env.example" "%~dp0server\.env" >nul 2>&1
if not exist "%~dp0server\.env" goto fail
echo        created server\.env from the template
echo        (no API key yet -- Real runs with its built-in mock model)
goto env_done
:env_ready
echo        server\.env already present
:env_done

echo [3/5] Installing frontend dependencies...
if exist "%~dp0client\node_modules" goto deps_ready
cd /d "%~dp0client"
call npm install
if errorlevel 1 goto fail
goto deps_done
:deps_ready
echo        already installed
:deps_done

echo [4/5] Compiling backend (first run: a few minutes)...
cd /d "%~dp0server"
rem Kill any stale backend first: a running real-server.exe locks the exe on
rem Windows so cargo build cannot overwrite it (os error 5 denied access).
rem Ignore errors if it is not running.
taskkill /F /IM real-server.exe >nul 2>&1
timeout /t 1 /nobreak >nul
call cargo build
if errorlevel 1 goto fail

echo [5/5] Starting backend and desktop shell...
rem Data root -- same resolution order as the backend (server/src/path/data_root.rs):
rem   REAL_DATA_DIR > %APPDATA%\real-agent\data_dir.txt > D:\RealData > %APPDATA%\real-agent
rem The backend defaults to the D drive now; this script has to follow, otherwise the
rem log lands in the old C-drive folder and the panel's "data directory" looks empty.
set "DATA_ROOT="
if defined REAL_DATA_DIR set "DATA_ROOT=%REAL_DATA_DIR%"
if not defined DATA_ROOT if exist "%APPDATA%\real-agent\data_dir.txt" call :read_marker
if not defined DATA_ROOT if exist "D:\" set "DATA_ROOT=D:\RealData"
if not defined DATA_ROOT set "DATA_ROOT=%APPDATA%\real-agent"
set "LOGDIR=%DATA_ROOT%\logs"
echo        data root: %DATA_ROOT%
if not exist "%LOGDIR%" mkdir "%LOGDIR%"
set "LOG=%LOGDIR%\backend.log"
rem Log rotation. backend.log can be left locked by a stray process that
rem inherited the handle from an earlier run: cmd then cannot open it, the
rem whole command dies, and the server never starts. Test file-system state
rem instead of errorlevel, because cmd does not always set errorlevel when a
rem redirect target cannot be opened.
if not exist "%LOG%" goto log_ready
move /y "%LOG%" "%LOGDIR%\backend-prev.log" >nul 2>&1
if not exist "%LOG%" goto log_ready
for /f %%i in ('powershell -NoProfile -Command "Get-Date -Format yyyyMMdd-HHmmss"') do set "STAMP=%%i"
set "LOG=%LOGDIR%\backend-%STAMP%.log"
echo        [WARN] backend.log is locked by a stray process, writing to:
echo               %LOG%
:log_ready
rem /B keeps this window as the only console: the backend shares it and writes
rem to the log file. A failed start is still visible, because the probe below
rem prints the log tail when the port never opens.
start "" /B cmd /c "target\debug\real-server.exe >> %LOG% 2>&1"
set /a tries=0
:wait_backend
ping -n 2 127.0.0.1 >nul 2>&1
rem Probe the port, not the HTTP body: no dependency on curl.exe being on PATH.
powershell -NoProfile -Command "try{$c=New-Object Net.Sockets.TcpClient;$c.Connect('127.0.0.1',8943);$c.Close();exit 0}catch{exit 1}"
if not errorlevel 1 goto backend_ok
set /a tries+=1
if %tries% lss 15 goto wait_backend
echo.
echo [ERROR] Backend did not come up after 30s. Last 25 log lines:
echo ------------------------------------------------------------
powershell -NoProfile -Command "Get-Content -Tail 25 '%LOG%'"
echo ------------------------------------------------------------
echo Fix the error above, then run this script again.
pause
goto eof
:backend_ok
echo        backend is up (log: %LOG%)

rem ---- Local experience services: bge-m3 (8082) / qwen3-1.7b (8083) -------
rem D:\606\2026-12-17-23-02-05 experience system depends on these llama-server:
rem   8082 bge-m3      embeddings  -ngl 99 (GPU); -b/-ub 4096 (default 512 -> 500 on batch)
rem   8083 qwen3-1.7b  polish      (--jinja chat template)
rem Skip when the port is already listening (idempotent); never blocks Real startup.
set "LLAMA_DIR=D:\AI Model\vendor\llama-b9935-cuda"
set "BGE_MODEL=D:\AI Model\embedding\bge-m3-Q8_0.gguf"
set "QWEN_MODEL=D:\AI Model\small\qwen3-1.7b-q4km.gguf"
if not exist "%LLAMA_DIR%\llama-server.exe" goto llama_skip
powershell -NoProfile -Command "try{$c=New-Object Net.Sockets.TcpClient;$c.Connect('127.0.0.1',8082);$c.Close();exit 0}catch{exit 1}"
if not errorlevel 1 goto bge_ready
if not exist "%BGE_MODEL%" goto bge_ready
echo        starting bge-m3 on 8082...
start "" /B /D "%LLAMA_DIR%" llama-server.exe -m "%BGE_MODEL%" --port 8082 --host 127.0.0.1 -c 8192 -b 4096 -ub 4096 -ngl 99 --threads 4 --embedding >> "%LOGDIR%\bge-m3.log" 2>&1
:bge_ready
powershell -NoProfile -Command "try{$c=New-Object Net.Sockets.TcpClient;$c.Connect('127.0.0.1',8083);$c.Close();exit 0}catch{exit 1}"
if not errorlevel 1 goto qwen_ready
if not exist "%QWEN_MODEL%" goto qwen_ready
echo        starting qwen3-1.7b on 8083...
start "" /B /D "%LLAMA_DIR%" llama-server.exe -m "%QWEN_MODEL%" --port 8083 --host 127.0.0.1 -c 4096 -ngl 99 --threads 6 --jinja >> "%LOGDIR%\qwen3.log" 2>&1
:qwen_ready
:llama_skip

echo        starting the Real window -- Tauri compiles it on first run,
echo        which can take a few minutes too.
cd /d "%~dp0client"
rem Tauri's beforeDevCommand (npm run dev) binds 8618 itself. A Vite child
rem left behind by a cancelled run still owns that port, so clear it first.
rem Only kill a listener whose command line is actually vite.js -- never an
rem unrelated program that happens to use 8618.
rem Fast path: bind probe (no WMI, ~0ms). Get-NetTCPConnection / Get-CimInstance
rem have been observed to hang system-wide (netstat too), which froze the whole
rem launcher on this line for minutes. Only when the port is actually taken do we
rem fall back to the WMI lookup -- wrapped in a 6s hard timeout so a wedged WMI
rem service can never stall startup again.
echo        checking port 8618 for a stale Vite...
powershell -NoProfile -Command "$ErrorActionPreference='SilentlyContinue'; try{$l=[System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback,8618);$l.Start();$l.Stop();Write-Host '       port 8618 is free';exit 0}catch{}; $j=Start-Job -ArgumentList 8618 { param($port) $c=Get-NetTCPConnection -LocalPort $port -State Listen | Select-Object -First 1; if($c){ Get-CimInstance Win32_Process -Filter ('ProcessId = ' + $c.OwningProcess) } }; if(Wait-Job $j -Timeout 6){ $p=Receive-Job $j; if($p -and $p.CommandLine -match 'vite'){ Stop-Process -Id $p.ProcessId -Force; Write-Host ('       stopped stale Vite PID ' + $p.ProcessId) } else { Write-Host ('       port 8618 is held by PID ' + $p.ProcessId + ' (' + $p.Name + '); leaving it alone') } } else { Write-Host '       port 8618 is taken and process query timed out; skipping stale-Vite check' }; Remove-Job $j -Force"
call npm run tauri dev
goto eof

:no_node
echo.
echo [ERROR] Node.js not found.
echo         Looked in: %%REAL_NODE_HOME%%, .\.toolchain\node,
echo         ..\tools\node-v26.5.0-win-x64, D:\tools\node-v26.5.0-win-x64,
echo         and PATH. Keep the portable folder in one of those places,
echo         or set REAL_NODE_HOME to its full path, then run again.
echo.
pause
exit /b 1

:no_cargo
echo.
echo [ERROR] Rust/cargo not found.
echo         Looked in PATH, ..\tools\cargo\bin and D:\tools\cargo\bin.
echo         If you use a portable rustup, keep cargo\bin, rustup and
echo         the installed toolchains together under ..\tools, or set
echo         RUSTUP_HOME / CARGO_HOME yourself, then run again.
echo.
pause
exit /b 1

:fail
echo.
echo Build failed. Check the output above.
pause
exit /b 1

:read_marker
rem First line of the marker file = data root chosen in the settings panel (empty = unset)
for /f "usebackq delims=" %%L in ("%APPDATA%\real-agent\data_dir.txt") do if not defined DATA_ROOT set "DATA_ROOT=%%L"
goto :eof

:eof
endlocal
