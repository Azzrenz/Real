# -*- coding: utf-8 -*-
"""Real 的电脑操作底座：截屏、鼠标、键盘（Windows）。

不依赖第三方输入库：鼠标键盘走 user32（SetCursorPos / mouse_event / SendInput），
截屏走 Pillow 的 ImageGrab。每次调用是一个独立进程，执行一次动作就退出 ——
没有常驻守护，不留状态，这也是它能被 `computer` 工具安全调度成一步一动作的前提。

用法：python computer_use.py '<json>'
  {"action":"screenshot","path":"C:/.../shot.png"}
  {"action":"click","x":100,"y":200,"button":"left"}
  {"action":"double_click","x":..,"y":..} / {"action":"right_click",...}
  {"action":"move","x":..,"y":..}
  {"action":"type","text":"你好"}
  {"action":"key","keys":"ctrl+s"} / "enter" / "ctrl+shift+t"
  {"action":"scroll","delta":-3}     # 正=上滚 负=下滚（鼠标滚轮格数）
  {"action":"drag","x":..,"y":..,"x2":..,"y2":..}
输出：截屏带 scale/screen_w/screen_h；点击类动作若带 scale/screen_w/screen_h，
      坐标按**图上像素**换算成屏幕像素，越界直接报错。
  {"action":"wait","ms":500}
输出一行 JSON：{"ok":true,...} 或 {"ok":false,"error":"..."}
"""
import ctypes
import json
import os
import sys
import tempfile
import time
from ctypes import wintypes

user32 = ctypes.windll.user32

# 高 DPI 屏：不声明感知，截图与鼠标坐标会按缩放比错位（125% 常见）
try:
    ctypes.windll.shcore.SetProcessDpiAwareness(2)
except Exception:
    try:
        user32.SetProcessDPIAware()
    except Exception:
        pass

KEYEVENTF_KEYUP = 0x0002
KEYEVENTF_UNICODE = 0x0004
MOUSEEVENTF = {
    "left": (0x0002, 0x0004),
    "right": (0x0008, 0x0010),
    "middle": (0x0020, 0x0040),
}
WHEEL = 0x0800

VK = {
    "ctrl": 0x11, "control": 0x11, "alt": 0x12, "shift": 0x10, "win": 0x5B,
    "enter": 0x0D, "return": 0x0D, "esc": 0x1B, "escape": 0x1B, "tab": 0x09,
    "space": 0x20, "backspace": 0x08, "delete": 0x2E, "del": 0x2E,
    "up": 0x26, "down": 0x28, "left": 0x25, "right": 0x27,
    "home": 0x24, "end": 0x23, "pageup": 0x21, "pagedown": 0x22,
    "minus": 0xBD, "equal": 0xBB, "comma": 0xBC, "period": 0xBE,
    "slash": 0xBF, "backslash": 0xDC, "semicolon": 0xBA, "quote": 0xDE,
    "bracketleft": 0xDB, "bracketright": 0xDD, "grave": 0xC0,
}
for _i in range(1, 13):
    VK["f%d" % _i] = 0x6F + _i


class KEYBDINPUT(ctypes.Structure):
    _fields_ = [("wVk", wintypes.WORD), ("wScan", wintypes.WORD),
                ("dwFlags", wintypes.DWORD), ("time", wintypes.DWORD),
                ("dwExtraInfo", ctypes.c_size_t)]


class MOUSEINPUT(ctypes.Structure):
    _fields_ = [("dx", wintypes.LONG), ("dy", wintypes.LONG),
                ("mouseData", wintypes.DWORD), ("dwFlags", wintypes.DWORD),
                ("time", wintypes.DWORD), ("dwExtraInfo", ctypes.c_size_t)]


class _INPUTUNION(ctypes.Union):
    _fields_ = [("ki", KEYBDINPUT), ("mi", MOUSEINPUT)]


class INPUT(ctypes.Structure):
    _fields_ = [("type", wintypes.DWORD), ("u", _INPUTUNION)]


def _send_inputs(inputs):
    n = len(inputs)
    arr = (INPUT * n)(*inputs)
    sent = user32.SendInput(n, arr, ctypes.sizeof(INPUT))
    if sent != n:
        raise RuntimeError("SendInput 只送出 %d/%d（可能被前台窗口的完整性级别拦截）" % (sent, n))


def _key(vk, up=False):
    flags = KEYEVENTF_KEYUP if up else 0
    user32.keybd_event(vk, 0, flags, 0)


def _move(x, y):
    user32.SetCursorPos(int(x), int(y))


def _mouse(flags, data=0):
    user32.mouse_event(flags, 0, 0, int(data), 0)


def _click(x, y, button="left", clicks=1):
    down, up = MOUSEEVENTF.get(button, MOUSEEVENTF["left"])
    _move(x, y)
    time.sleep(0.05)
    for _ in range(max(1, int(clicks))):
        _mouse(down)
        time.sleep(0.02)
        _mouse(up)
        time.sleep(0.06)


def _type_text(text):
    for ch in text:
        if ch == "\n":
            _key(0x0D); time.sleep(0.02); _key(0x0D, True)
            continue
        if ch == "\r":
            continue
        code = ord(ch)
        if code > 0xFFFF:
            # 少数 emoji：拆代理对，按 UTF-16 两个单元送
            code -= 0x10000
            units = [0xD800 + (code >> 10), 0xDC00 + (code & 0x3FF)]
        else:
            units = [code]
        for u in units:
            _send_inputs([
                INPUT(type=1, u=_INPUTUNION(ki=KEYBDINPUT(0, u, KEYEVENTF_UNICODE, 0, 0))),
                INPUT(type=1, u=_INPUTUNION(ki=KEYBDINPUT(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP, 0, 0))),
            ])
        time.sleep(0.008)


def _vk_of(name):
    n = name.strip().lower()
    if n in VK:
        return VK[n]
    if len(n) == 1:
        res = user32.VkKeyScanW(ord(n))
        if res != -1 and (res & 0xFF) != 0xFF:
            return res & 0xFF
    raise ValueError("不认识的按键: %s" % name)


def _press_combo(keys):
    parts = [p for p in keys.replace(" ", "").split("+") if p]
    if not parts:
        raise ValueError("keys 为空")
    downs = [_vk_of(p) for p in parts]
    for vk in downs:
        _key(vk); time.sleep(0.01)
    for vk in reversed(downs):
        _key(vk, True); time.sleep(0.01)


def _coord_scale(a):
    """截屏图被缩放过时，模型给的坐标是**图上像素**，要换算回屏幕像素。

    scale = 保存图宽 / 屏幕宽（由上一次截屏算出，随动作一起带下来）。
    没有 scale（没截过屏）就按 1:1 处理。
    """
    try:
        s = float(a.get("scale") or 1.0)
    except Exception:
        s = 1.0
    return s if s > 0 else 1.0


def _coord_origin(a):
    """截屏区域的屏幕起点（多屏时 virtual screen 的左上角，单屏/主屏是 0,0）。"""
    try:
        return int(a.get("origin_x") or 0), int(a.get("origin_y") or 0)
    except Exception:
        return 0, 0


def _coord_xy(a):
    s = _coord_scale(a)
    ox, oy = _coord_origin(a)
    return int(round(float(a["x"]) / s)) + ox, int(round(float(a["y"]) / s)) + oy


def _guard_bounds(a, x, y):
    """越界就直接报错（含截屏范围与缩放比）——让模型自己重新截图，而不是盲点。"""
    sw = int(a.get("screen_w") or 0)
    sh = int(a.get("screen_h") or 0)
    ox, oy = _coord_origin(a)
    if sw and sh and not (ox <= x < ox + sw and oy <= y < oy + sh):
        raise ValueError(
            "坐标 (%d,%d) 超出截屏范围 %dx%d（起点 %d,%d；按图缩放 %.4f 换算后）；"
            "请重新截屏、按新图上的像素重给"
            % (x, y, sw, sh, ox, oy, _coord_scale(a)))


def _enum_monitors():
    """全部显示器：[(left, top, right, bottom, is_primary)]，按 (left, top) 排序。
    下标 +1 就是 monitor 编号（截图结果里给模型看）。"""
    rects = []
    proc_t = ctypes.WINFUNCTYPE(
        ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p,
        ctypes.POINTER(wintypes.RECT), ctypes.c_void_p)

    class MONITORINFO(ctypes.Structure):
        _fields_ = [("cbSize", wintypes.DWORD), ("rcMonitor", wintypes.RECT),
                    ("rcWork", wintypes.RECT), ("dwFlags", wintypes.DWORD)]

    def _cb(hmon, hdc, lprect, lparam):
        mi = MONITORINFO()
        mi.cbSize = ctypes.sizeof(MONITORINFO)
        if user32.GetMonitorInfoW(ctypes.c_void_p(hmon), ctypes.byref(mi)):
            r = mi.rcMonitor
            rects.append((r.left, r.top, r.right, r.bottom, bool(mi.dwFlags & 1)))
        return 1

    user32.EnumDisplayMonitors(0, 0, proc_t(_cb), 0)
    rects.sort(key=lambda m: (m[0], m[1]))
    return rects


def _monitor_list(mons):
    return [{"i": i + 1, "x": m[0], "y": m[1], "w": m[2] - m[0], "h": m[3] - m[1],
             "primary": m[4]} for i, m in enumerate(mons)]



# ── 后台语义通道：Windows UI Automation（默认路径，不截屏、不挪鼠标、不抢焦点） ───────
# 原则取自 Freefall 的 Background 默认模式 + CLEF 的 semantic 寻址：
#   · 窗口用 W# 引用（`windows` 列出），元素用 #N 引用（`ui` 快照）；
#   · 动作只走控件自己暴露的 UIA Pattern（Invoke / SelectionItem / Toggle / ExpandCollapse /
#     Value / ScrollItem），全程不移动真实光标、不需要目标窗口在前台；
#   · 快照落盘在 %TEMP%/real_cua/uia_state.json，跨进程可用；执行前校验签名，界面变了
#     就报错让模型重新 `ui`，绝不盲点。
_STATE_PATH = os.path.join(tempfile.gettempdir(), "real_cua", "uia_state.json")
_PAT_ORDER = ("Invoke", "Value", "Toggle", "SelectionItem", "ExpandCollapse",
              "ScrollItem", "LegacyIAccessible", "RangeValue", "Scroll")
# 有名字就值得列出的信息型角色；容器类只有带名字且带动作才列出
_INFO_ROLES = {"Text", "Edit", "Document", "Button", "CheckBox", "RadioButton", "ComboBox",
               "Hyperlink", "SplitButton", "ListItem", "TreeItem", "TabItem", "MenuItem",
               "DataItem", "Header", "HeaderItem", "Image", "Slider", "Spinner", "RibbonItem"}
_CONTAINER_ROLES = {"Pane", "Group", "Custom", "Window", "TitleBar", "ToolBar", "MenuBar",
                    "AppBar", "ScrollBar", "Thumb", "ToolTip", "Separator"}


def _auto():
    import uiautomation as auto
    try:
        auto.SetGlobalSearchTimeout(1.2)
    except Exception:
        pass
    return auto


def _load_uia_state():
    try:
        with open(_STATE_PATH, "r", encoding="utf-8") as f:
            return json.load(f)
    except Exception:
        return {"windows": {}, "elements": {}}


def _save_uia_state(st):
    d = os.path.dirname(_STATE_PATH)
    os.makedirs(d, exist_ok=True)
    tmp = _STATE_PATH + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(st, f, ensure_ascii=False)
    os.replace(tmp, _STATE_PATH)


def _short_role(ct):
    ct = ct or ""
    return ct[:-7] if ct.endswith("Control") else ct


def _pat_names(c):
    out = []
    for pn in _PAT_ORDER:
        fn = getattr(c, "Get" + pn + "Pattern", None)
        if not fn:
            continue
        try:
            if fn() is not None:
                out.append(pn)
        except Exception:
            pass
    return out


def _act_windows(st):
    auto = _auto()
    fg = user32.GetForegroundWindow()
    rows = []
    for w in auto.GetRootControl().GetChildren():
        try:
            hwnd = w.NativeWindowHandle
            if not hwnd:
                continue
            cls = w.ClassName or ""
            if cls in ("Progman", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "WorkerW",
                       "ApplicationFrameWindow", "IME", "MSCTFIME UI"):
                continue
            title = (w.Name or "").strip()
            if not title:
                continue
            rows.append({"hwnd": int(hwnd), "title": title[:70], "pid": int(w.ProcessId or 0),
                         "class": cls, "front": int(hwnd) == int(fg)})
        except Exception:
            pass
    # 前台窗口排最前，其余保持系统 Z 序
    rows.sort(key=lambda r: (not r["front"],))
    rows = rows[:30]
    windows = {}
    out = []
    for i, r in enumerate(rows):
        ref = "W%d" % (i + 1)
        windows[ref] = {"hwnd": r["hwnd"], "title": r["title"]}
        out.append({"ref": ref, "title": r["title"], "hwnd": r["hwnd"], "pid": r["pid"],
                    "front": r["front"]})
    st["windows"] = windows
    st["elements"] = {}
    _save_uia_state(st)
    return {"ok": True, "windows": out, "foreground": next((r["ref"] for r in out if r["front"]), None)}


def _resolve_window(auto, sel, st):
    """window 参数：W# 引用 / hwnd 数字 / 标题片段 / 省略=前台窗口。"""
    if sel is None or str(sel).strip() == "":
        hwnd = "W#"
        pass
    s = "" if sel is None else str(sel).strip()
    if not s:
        fg = int(user32.GetForegroundWindow())
        w = auto.ControlFromHandle(fg)
        if not w:
            raise ValueError("当前没有前台窗口；用 windows 列窗口后指定 window=W# 或标题")
        return w, fg, None
    key = s.upper().lstrip("#")
    if key in st.get("windows", {}):
        hwnd = int(st["windows"][key]["hwnd"])
        w = auto.ControlFromHandle(hwnd)
        if not w:
            raise ValueError("窗口 %s 已关闭：请重新 windows" % s)
        return w, hwnd, key
    if s.isdigit():
        hwnd = int(s)
        w = auto.ControlFromHandle(hwnd)
        if not w:
            raise ValueError("hwnd %s 不存在：请重新 windows" % s)
        return w, hwnd, None
    low = s.lower()
    for w in auto.GetRootControl().GetChildren():
        try:
            if w.NativeWindowHandle and low in (w.Name or "").lower():
                return w, int(w.NativeWindowHandle), None
        except Exception:
            pass
    raise ValueError("找不到标题含 %r 的窗口：先用 `windows` 看窗口列表" % s)


def _snapshot_window(win, hwnd, query, max_n, max_depth):
    """DFS 跑一遍目标窗口的 UIA 树，返回 (elements, entries_for_state, truncated)。"""
    started = time.time()
    visited = [0]
    truncated = [False]
    found = []

    def walk(ctrl, path, depth):
        if depth > max_depth or len(found) >= max_n or visited[0] > 6000 or time.time() - started > 8:
            truncated[0] = True
            return
        try:
            kids = ctrl.GetChildren()
        except Exception:
            return
        for i, ch in enumerate(kids):
            if len(found) >= max_n:
                truncated[0] = True
                return
            visited[0] += 1
            if visited[0] > 6000:
                truncated[0] = True
                return
            try:
                role = _short_role(ch.ControlTypeName)
                name = (ch.Name or "").strip()
                aid = (ch.AutomationId or "").strip()
                cls = ch.ClassName or ""
            except Exception:
                continue
            try:
                off = bool(ch.IsOffscreen)
            except Exception:
                off = False
            pats = _pat_names(ch)
            act_pats = [p for p in pats if p != "LegacyIAccessible"]
            if not off:
                want = act_pats or (name and role in _INFO_ROLES)
                if not want and name and role not in _CONTAINER_ROLES:
                    want = True
                if want and name and len(name) > 60:
                    name = name[:60]
                if want and query:
                    q = query.lower()
                    if q not in name.lower() and q not in role.lower() and q not in aid.lower():
                        want = False
                if want and (name or act_pats):
                    val = None
                    if "Value" in pats and role in ("Edit", "ComboBox", "Spinner", "Document"):
                        try:
                            v = ch.GetValuePattern().Value
                            if v:
                                val = str(v)[:60]
                        except Exception:
                            pass
                    elem = {"role": role, "name": name, "patterns": act_pats}
                    if aid:
                        elem["id"] = aid
                    if val:
                        elem["value"] = val
                    try:
                        if not ch.IsEnabled:
                            elem["enabled"] = False
                    except Exception:
                        pass
                    found.append((elem, {"hwnd": int(hwnd), "path": path + [i],
                                         "sig": [role, name, aid, cls]}))
            if not off:
                walk(ch, path + [i], depth + 1)

    walk(win, [], 0)
    return found, truncated[0], visited[0]


def _act_ui(a, st):
    auto = _auto()
    sel = a.get("window")
    win, hwnd, wref = _resolve_window(auto, sel, st)
    query = (a.get("query") or "").strip()
    try:
        max_n = int(a.get("max") or 100)
    except Exception:
        max_n = 100
    max_n = max(1, min(200, max_n))
    try:
        max_depth = int(a.get("depth") or 14)
    except Exception:
        max_depth = 14
    found, truncated, visited = _snapshot_window(win, hwnd, query, max_n, max_depth)
    st["elements"] = {}
    elements = []
    for i, (e, ent) in enumerate(found):
        ref = "#%d" % (i + 1)
        e["ref"] = ref
        st["elements"][ref] = ent
        elements.append(e)
    _save_uia_state(st)
    try:
        title = (win.Name or "").strip()[:80]
        fg = int(hwnd) == int(user32.GetForegroundWindow())
    except Exception:
        title, fg = "", False
    res = {"ok": True, "window": {"ref": wref, "title": title, "hwnd": int(hwnd), "front": fg},
           "count": len(elements), "elements": elements, "truncated": truncated,
           "scanned": visited}
    if not elements:
        res["hint"] = ("这个窗口没暴露可操作/可读的 UIA 元素（Qt/自绘/游戏界面常见）。"
                       "后台模式不会退回坐标点击；可用该应用的命令行/快捷键，"
                       "或请用户在设置里切到接管模式（drive）。")
    if truncated:
        res["hint"] = "元素太多只列了前 %d 个：用 query 过滤名字/角色，或窗口内先切到目标页面再 ui" % len(elements)
    return res


def _walk_path(root, path, sig):
    cur = root
    for idx in path:
        try:
            kids = cur.GetChildren()
        except Exception:
            return None
        if idx >= len(kids) or idx < 0:
            return None
        cur = kids[idx]
    try:
        cur_sig = [_short_role(cur.ControlTypeName), (cur.Name or "").strip(),
                   (cur.AutomationId or "").strip(), cur.ClassName or ""]
    except Exception:
        return None
    return cur if cur_sig[:3] == sig[:3] else None


def _search_sig(root, sig):
    want_role, want_name, want_aid = sig[0], sig[1], sig[2]
    hits = []
    visited = [0]

    def walk(c, d=0):
        if d > 14 or visited[0] > 6000 or len(hits) > 2:
            return
        try:
            kids = c.GetChildren()
        except Exception:
            return
        for ch in kids:
            visited[0] += 1
            try:
                if (_short_role(ch.ControlTypeName) == want_role
                        and (ch.Name or "").strip() == want_name
                        and (not want_aid or (ch.AutomationId or "").strip() == want_aid)):
                    hits.append(ch)
            except Exception:
                pass
            walk(ch, d + 1)

    walk(root)
    return hits[0] if len(hits) == 1 else None


def _find_elem(auto, st, ref):
    key = "#" + str(ref).strip().lstrip("#")
    ent = st.get("elements", {}).get(key)
    if not ent:
        raise ValueError("ref=%s 不在最近一次 ui 快照里：先 `ui` 看元素表再 act" % ref)
    root = auto.ControlFromHandle(int(ent["hwnd"]))
    if not root:
        raise ValueError("目标窗口已关闭：重新 `windows` / `ui`")
    ctrl = _walk_path(root, ent["path"], ent["sig"])
    if ctrl is None:
        ctrl = _search_sig(root, ent["sig"])
    if ctrl is None:
        raise ValueError("元素 %s「%s」(%s) 已不存在或界面已变化：重新 `ui` 看最新元素表"
                         % (key, ent["sig"][1], ent["sig"][0]))
    return ctrl, ent


def _do_elem_action(ctrl, op, text, ent):
    def pat(pn):
        fn = getattr(ctrl, "Get" + pn + "Pattern", None)
        if not fn:
            return None
        try:
            return fn()
        except Exception:
            return None

    try:
        if not ctrl.IsEnabled:
            raise ValueError("元素 %s「%s」当前禁用（disabled），先看界面状态"
                             % (ent["sig"][0], ent["sig"][1]))
    except ValueError:
        raise
    except Exception:
        pass
    op = (op or "").strip().lower()
    if op == "set_value":
        if text is None:
            raise ValueError("set_value 需要 text 参数")
        p = pat("Value")
        if p is not None:
            p.SetValue(str(text))
            return "Value.SetValue"
        p = pat("LegacyIAccessible")
        if p is not None:
            try:
                p.SetValue(str(text))
                return "Legacy.SetValue"
            except Exception:
                pass
        raise ValueError("元素不支持设值（可用动作：%s）；后台模式不能模拟键盘，"
                         "需要输入请用带 Value 模式的输入框，或切接管模式" % (op, ))
    if op in ("", "click", "invoke", "press"):
        p = pat("Invoke")
        if p is not None:
            p.Invoke()
            return "Invoke.Invoke"
        if op in ("", "click"):
            p = pat("SelectionItem")
            if p is not None:
                p.Select()
                return "SelectionItem.Select"
            p = pat("Toggle")
            if p is not None:
                p.Toggle()
                return "Toggle.Toggle"
            p = pat("ExpandCollapse")
            if p is not None:
                try:
                    state = int(p.ExpandCollapseState)
                except Exception:
                    state = 1
                if state == 1:
                    p.Collapse()
                    return "ExpandCollapse.Collapse"
                p.Expand()
                return "ExpandCollapse.Expand"
        p = pat("LegacyIAccessible")
        if p is not None:
            try:
                p.DoDefaultAction()
                return "Legacy.DoDefaultAction"
            except Exception:
                pass
        raise ValueError("元素「%s」没有可调用的 UIA 动作（后台无法执行它）：换用其子元素/菜单项，"
                         "或看该应用有没有命令行接口" % ent["sig"][1])
    if op == "toggle":
        p = pat("Toggle")
        if p is None:
            p = pat("ExpandCollapse")
            if p is not None:
                return _do_elem_action(ctrl, "click", None, ent)
            raise ValueError("元素不支持 toggle")
        p.Toggle()
        return "Toggle.Toggle"
    if op == "select":
        p = pat("SelectionItem")
        if p is None:
            raise ValueError("元素不支持 select")
        p.Select()
        return "SelectionItem.Select"
    if op in ("expand", "collapse"):
        p = pat("ExpandCollapse")
        if p is None:
            raise ValueError("元素不支持 expand/collapse")
        if op == "expand":
            p.Expand()
        else:
            p.Collapse()
        return "ExpandCollapse.%s" % op.capitalize()
    if op == "scroll_into_view":
        p = pat("ScrollItem")
        if p is None:
            raise ValueError("元素不支持 scroll_into_view")
        p.ScrollIntoView()
        return "ScrollItem.ScrollIntoView"
    raise ValueError("不认识的 op=%s（可用：invoke/click、set_value、toggle、select、expand、collapse、scroll_into_view）" % op)


def _act_act(a, st):
    auto = _auto()
    ctrl, ent = _find_elem(auto, st, a.get("ref"))
    op = a.get("op")
    text = a.get("text")
    did = _do_elem_action(ctrl, op, text, ent)
    time.sleep(0.18)
    return {"ok": True, "ref": "#" + str(a.get("ref")).strip().lstrip("#"),
            "did": did, "role": ent["sig"][0], "name": ent["sig"][1]}


def act(a):
    action = a.get("action", "")
    if action == "screenshot":
        path = a.get("path")
        if not path:
            raise ValueError("screenshot 需要 path")
        from PIL import ImageGrab
        mons = _enum_monitors()
        mon = a.get("monitor")
        mon_s = "" if mon is None else str(mon).strip().lower()
        # 只抓一块屏（更清晰）：默认主屏；数字 = 第 N 块屏
        if mon_s in ("", "primary") or mon_s.isdigit():
            idx = 0
            if mon_s.isdigit():
                idx = int(mon_s) - 1
                if not (0 <= idx < len(mons)):
                    raise ValueError("monitor=%s 不存在（共 %d 块屏，编号 1..%d，或 all）"
                                     % (mon, len(mons), len(mons)))
            else:
                prim = next((i for i, m in enumerate(mons) if m[4]), 0)
                idx = prim
            l, t, r, b = (mons[idx][0], mons[idx][1], mons[idx][2], mons[idx][3]) if mons else (0, 0, user32.GetSystemMetrics(0), user32.GetSystemMetrics(1))
            img = ImageGrab.grab(bbox=(l, t, r, b))
            ox, oy = l, t
            all_screens = False
        elif mon_s == "all":
            img = ImageGrab.grab(all_screens=True)
            ox, oy = user32.GetSystemMetrics(76), user32.GetSystemMetrics(77)
            all_screens = True
        else:
            raise ValueError("monitor=%s 不认识（可填 primary / all / 屏幕编号 1..%d）"
                             % (mon, max(1, len(mons))))
        w, h = img.size
        max_side = int(a.get("max_side") or 1600)
        if max(w, h) > max_side:
            scale = max_side / float(max(w, h))
            img = img.resize((max(1, int(w * scale)), max(1, int(h * scale))))
        img.save(path)
        pt = wintypes.POINT()
        user32.GetCursorPos(ctypes.byref(pt))
        scale = (img.size[0] / float(w)) if w else 1.0
        return {"ok": True, "path": path, "width": w, "height": h,
                "saved_width": img.size[0], "saved_height": img.size[1],
                "scale": scale, "origin_x": ox, "origin_y": oy,
                "all_screens": all_screens,
                "monitor": "all" if all_screens else (mon_s if mon_s.isdigit() else "primary"),
                "monitors": _monitor_list(mons),
                "cursor": [pt.x, pt.y]}
    if action == "cursor":
        pt = wintypes.POINT()
        user32.GetCursorPos(ctypes.byref(pt))
        return {"ok": True, "x": pt.x, "y": pt.y}
    if action == "click":
        x, y = _coord_xy(a)
        _guard_bounds(a, x, y)
        _click(x, y, a.get("button", "left"), a.get("clicks", 1))
        return {"ok": True}
    if action == "double_click":
        x, y = _coord_xy(a)
        _guard_bounds(a, x, y)
        _click(x, y, a.get("button", "left"), 2)
        return {"ok": True}
    if action == "right_click":
        x, y = _coord_xy(a)
        _guard_bounds(a, x, y)
        _click(x, y, "right", 1)
        return {"ok": True}
    if action == "move":
        x, y = _coord_xy(a)
        _guard_bounds(a, x, y)
        _move(x, y)
        return {"ok": True}
    if action == "type":
        _type_text(a.get("text", ""))
        return {"ok": True, "chars": len(a.get("text", ""))}
    if action == "key":
        _press_combo(a.get("keys", ""))
        return {"ok": True}
    if action == "scroll":
        delta = int(a.get("delta", 0))
        _mouse(WHEEL, delta * 120)
        return {"ok": True}
    if action == "drag":
        x, y = _coord_xy(a)
        s = _coord_scale(a)
        ox, oy = _coord_origin(a)
        x2 = int(round(float(a["x2"]) / s)) + ox
        y2 = int(round(float(a["y2"]) / s)) + oy
        _guard_bounds(a, x, y)
        _guard_bounds(a, x2, y2)
        _move(x, y); time.sleep(0.05)
        _mouse(MOUSEEVENTF["left"][0]); time.sleep(0.05)
        steps = 12
        for i in range(1, steps + 1):
            _move(x + (x2 - x) * i // steps, y + (y2 - y) * i // steps)
            time.sleep(0.012)
        _mouse(MOUSEEVENTF["left"][1])
        return {"ok": True}
    if action == "wait":
        time.sleep(max(0.0, min(10.0, int(a.get("ms", 300)) / 1000.0)))
        return {"ok": True}
    if action == "windows":
        return _act_windows(_load_uia_state())
    if action == "ui":
        return _act_ui(a, _load_uia_state())
    if action == "act":
        return _act_act(a, _load_uia_state())
    raise ValueError("不支持的 action: %s" % action)


def main():
    try:
        a = json.loads(sys.argv[1]) if len(sys.argv) > 1 else {}
        out = act(a)
    except Exception as e:  # noqa: BLE001 —— 统一转成给模型看的错误，不让退出码变成玄学
        out = {"ok": False, "error": "%s: %s" % (type(e).__name__, e)}
    sys.stdout.write(json.dumps(out, ensure_ascii=False))


if __name__ == "__main__":
    main()
