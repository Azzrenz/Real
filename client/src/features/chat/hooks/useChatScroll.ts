import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { RefObject } from 'react';
import type { Round } from '../store/chatStore';
import { useSessionStore } from '../../sessions/store/sessionStore';

// The panel keeps the newest RENDER_WINDOW items mounted; "load earlier" grows
const RENDER_WINDOW = 60;

// ── 滚动：只有一条规则（容器模型）──────────────────────────────────────────────
//  · 新消息发送 = 给这轮定一个「锚点」：新提问落在视口上方 1/3 处；内容不够长时用
//    **尾部留白**补足可达距离，留白随内容长高逐帧缩小，内容超过一屏后自然归 0；
//  · 时刻**贴底**：只要用户没有主动往上滚，每次内容变高/变矮（流式输出、推理折叠、
//    工具卡、答案落版…）都由 ResizeObserver 同步把 scrollTop 写到最底。
//    ⇒ 新内容永远在输入框上方不被埋；内容变矮（折叠）时贴底会把下方内容钉在原屏幕位置；
//  · 只有用户意图能解除贴底（向上滚轮 / 触摸下滑 / ↑ PgUp Home / 向上拖滚动条），
//    滚回底部（距底 ≤ 8px）或点「回到底部」自动恢复。
//  · 没有任何弹簧/延迟补间：贴底写入是同步的（滞后 = 内容被拖到视口外）；
//    折叠本身已有逐帧高度动画，缓冲交给动画，不交给滚动。
//  · 「加载更早」只由按钮显式触发（长会话自动加载会重放上万事件，把视口顶飞）。
const NEAR_BOTTOM_PX = 8;
// 发送后新提问停在视口从上往下 1/3 处（上方留白不足由尾部留白兜住）
const ANCHOR_RATIO = 1 / 3;
// 一次内容增长超过这个量（大段回答落版/换格式/大工具卡插入）不瞬移：给一段 ≤360ms 的
// 缓出滑行「自动往上滚」，避免整屏一帧跳走；日常流式小增量仍逐帧同步落底。
const BIG_JUMP_PX = 44;
// 滑行限速：每帧最多前进 36px（约两行字），大增量也只是一段匀速上滚，不是一帧消失
const CHASE_MAX_STEP = 36;

function prefersReducedMotion(): boolean {
  return (
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches
  );
}

/** 事件是否发生在某个内部可滚元素上（思考小窗、代码块、工具输出…），不是主容器在滚。 */
function insideInnerScroller(target: EventTarget | null, root: HTMLElement): boolean {
  let n: Element | null = target instanceof Element ? target : null;
  while (n && n !== root) {
    if (n instanceof HTMLElement) {
      const oy = getComputedStyle(n).overflowY;
      if ((oy === 'auto' || oy === 'scroll') && n.scrollHeight > n.clientHeight + 1) return true;
    }
    n = n.parentElement;
  }
  return false;
}

// Scroll ownership of the chat body: anchor-on-send + sticky bottom container.
export function useChatScroll<TItem>({
  bodyRef,
  flowRef,
  items,
  live,
  lastUserMsgId,
}: {
  bodyRef: RefObject<HTMLDivElement | null>;
  flowRef: RefObject<HTMLDivElement | null>;
  items: TItem[];
  live: Round | null;
  lastUserMsgId: string;
}) {
  const stickRef = useRef(true);
  /** 锚点：新提问应停在的 scrollTop（文档坐标）。null = 老会话/重置，无留白、纯贴底。 */
  const anchorRef = useRef<number | null>(null);
  /** 当前加在 .chat-flow 上的尾部留白像素（唯一改 padding 的地方）。 */
  const padRef = useRef(0);
  /** 最近一次由我们写入的 scrollTop：onBodyScroll 用它区分「用户往上滚」与「被夹紧」。 */
  const lastSetRef = useRef(-1);
  const pendingAnchorRef = useRef(false);
  /** 大增量滑行（缓出）状态：起点 scrollTop、开始时间、时长、rAF id */
  const chaseStartRef = useRef(0);
  const chaseT0Ref = useRef(0);
  const chaseDurRef = useRef(0);
  const chaseRafRef = useRef(0);
  /** 只有「一轮结束」这一小段时间允许大增量滑行（收尾折叠/答案落版不整屏跳）；
   *  运行中一律即时贴底 —— 流式内容绝不允许滞后埋在输入框下。 */
  const smoothUntilRef = useRef(0);
  const prevLiveRef = useRef(!!live);

  const cancelChase = () => {
    if (chaseRafRef.current) {
      cancelAnimationFrame(chaseRafRef.current);
      chaseRafRef.current = 0;
    }
  };

  /** 从 from 滑向当前最底（缓出二次）；每帧重新读 max —— 滑行途中内容长高/折叠都跟得上。 */
  const startChase = (from: number, diff: number) => {
    cancelChase();
    chaseStartRef.current = from;
    chaseT0Ref.current = performance.now();
    chaseDurRef.current = Math.min(360, 90 + diff * 0.28);
    const step = (now: number) => {
      const el = bodyRef.current;
      if (!el || !stickRef.current) {
        chaseRafRef.current = 0;
        return;
      }
      const t = Math.min(1, (now - chaseT0Ref.current) / chaseDurRef.current);
      const ease = 1 - (1 - t) * (1 - t);
      const max = Math.max(0, el.scrollHeight - el.clientHeight);
      const prev = el.scrollTop;
      const target = chaseStartRef.current + (max - chaseStartRef.current) * ease;
      let next = prev + (target - prev);
      if (next - prev > CHASE_MAX_STEP) next = prev + CHASE_MAX_STEP;
      if (next > max) next = max;
      if (next - prev > 0.5) el.scrollTop = next;
      lastSetRef.current = el.scrollTop;
      // 到点后若限速还没追上（大增量），继续以每帧 ≤36px 走完，绝不最后一步瞬移
      if (t < 1 || Math.abs(max - el.scrollTop) > 1.5) {
        chaseRafRef.current = requestAnimationFrame(step);
      } else {
        el.scrollTop = max;
        lastSetRef.current = el.scrollTop;
        chaseRafRef.current = 0;
      }
    };
    chaseRafRef.current = requestAnimationFrame(step);
  };

  const applyPad = (pad: number) => {
    padRef.current = pad;
    const f = flowRef.current;
    if (!f) return;
    const v = pad > 0.5 ? `${Math.round(pad * 10) / 10}px` : '';
    if (f.style.paddingBottom !== v) f.style.paddingBottom = v;
  };

  /**
   * 唯一结算入口：
   *  1) 有锚点时把尾部留白调到「A + H − 自然高度」（内容长够就自然为 0）；
   *  2) 贴底状态把 scrollTop 同步写到最底。
   * 内容变矮时的浏览器夹紧不算用户意图：夹紧后 dist≈0，贴底保持。
   */
  const settle = () => {
    const el = bodyRef.current;
    if (!el) return;
    const A = anchorRef.current;
    if (A != null) {
      const base = el.scrollHeight - padRef.current;
      applyPad(Math.max(0, A + el.clientHeight - base));
    } else if (padRef.current !== 0) {
      applyPad(0);
    }
    if (stickRef.current) {
      const max = Math.max(0, el.scrollHeight - el.clientHeight);
      if (chaseRafRef.current) {
        // 正在滑行：目标每帧由 chase step 重新读 max，这里不抢写
      } else {
        const diff = max - el.scrollTop;
        if (
          diff > BIG_JUMP_PX &&
          performance.now() < smoothUntilRef.current &&
          !prefersReducedMotion()
        ) {
          startChase(el.scrollTop, diff);
        } else {
          if (Math.abs(diff) > 0.5) el.scrollTop = max;
          lastSetRef.current = el.scrollTop;
        }
      }
    }
  };

  /** 把刚发出的本地用户气泡锚到视口上方 1/3 处。找不到本地气泡（还没画出来）返回 false。 */
  const anchorToLatest = () => {
    const el = bodyRef.current;
    if (!el) return false;
    const target = el.querySelector<HTMLElement>('.msg-block.pin-target');
    // 只认本地刚追加的那条（local-…）：历史消息的 pin-target 是上次的，不重复锚
    const id = target?.dataset.msg ?? '';
    if (!target || !id.startsWith('local-')) return false;
    const c = el.getBoundingClientRect();
    const b = target.getBoundingClientRect();
    const docTop = el.scrollTop + (b.top - c.top);
    const A = Math.max(0, Math.round(docTop - el.clientHeight * ANCHOR_RATIO));
    // 清旧留白后按自然高度重新量
    applyPad(0);
    const base = el.scrollHeight;
    const need = Math.max(0, A + el.clientHeight - base);
    applyPad(need);
    cancelChase();
    anchorRef.current = A;
    stickRef.current = true;
    const max = Math.max(0, el.scrollHeight - el.clientHeight);
    el.scrollTop = Math.min(A, max);
    lastSetRef.current = el.scrollTop;
    return true;
  };

  /** 发给 ChatView：本轮发送后调用；等新气泡挂到 DOM 的下一帧由 layout effect 落锚。 */
  const requestAnchor = useCallback(() => {
    pendingAnchorRef.current = true;
  }, []);

  useLayoutEffect(() => {
    if (!pendingAnchorRef.current) return;
    if (anchorToLatest()) pendingAnchorRef.current = false;
  }, [lastUserMsgId, items.length]);

  const [expanded, setExpanded] = useState(0);
  const loadingEarlierRef = useRef(false);
  const renderStart = Math.max(0, items.length - RENDER_WINDOW * (1 + expanded));
  // Mirrored into a ref: loadEarlier is a stable callback and would otherwise close
  // over the value from its first render.
  const renderStartRef = useRef(0);
  renderStartRef.current = renderStart;
  const expandedRef = useRef(0);
  expandedRef.current = expanded;
  const itemsLenRef = useRef(0);
  itemsLenRef.current = items.length;
  const visibleItems = renderStart > 0 ? items.slice(renderStart) : items;

  /** Grow the render window until `idx` is mounted, so a jump target exists in the */
  const ensureIndexVisible = useCallback((idx: number) => {
    const pages = Math.ceil((itemsLenRef.current - idx) / RENDER_WINDOW) - 1;
    if (pages <= expandedRef.current) return true;
    setExpanded(pages);
    return false;
  }, []);

  /**
   * 「加载更早」：只在用户点按钮时触发。
   * 加载前后用**第一条可见消息**当锚点（而不是只看 scrollHeight 差值）：重放会重建节点、
   * 轮次与用户气泡穿插的位置也会变，按高度补差在有图/有懒加载内容时会越补越偏。
   * 锚点元素在重排后回到屏幕同一位置，用户视线不跳。
   */
  const loadEarlier = useCallback(async () => {
    if (loadingEarlierRef.current) return;
    const body = bodyRef.current;
    if (!body) return;
    loadingEarlierRef.current = true;
    const prevH = body.scrollHeight;
    const prevTop = body.scrollTop;
    // 取视口顶部第一条「内容」元素（跳过加载按钮）做锚点。
    const bodyTop = body.getBoundingClientRect().top;
    let anchorMsg = '';
    let anchorSeq = '';
    let anchorOffset = 0;
    for (const child of Array.from(body.querySelectorAll<HTMLElement>('.chat-flow > *'))) {
      if (child.classList.contains('load-earlier')) continue;
      const r = child.getBoundingClientRect();
      if (r.bottom <= bodyTop + 1) continue;
      if (child.dataset.msg) anchorMsg = child.dataset.msg;
      else if (child.dataset.seq) anchorSeq = child.dataset.seq;
      anchorOffset = r.top - bodyTop;
      break;
    }
    const restoreAnchor = () => {
      const apply = () => {
        const el = bodyRef.current;
        if (!el) return;
        const top = el.getBoundingClientRect().top;
        let hit: HTMLElement | null = null;
        if (anchorMsg) hit = el.querySelector<HTMLElement>(`.chat-flow > [data-msg="${CSS.escape(anchorMsg)}"]`);
        else if (anchorSeq) hit = el.querySelector<HTMLElement>(`.chat-flow > .assistant-unit[data-seq="${CSS.escape(anchorSeq)}"]`);
        if (hit) {
          const d = hit.getBoundingClientRect().top - top - anchorOffset;
          if (Math.abs(d) > 0.5) el.scrollTop += d;
        } else {
          const d = el.scrollHeight - prevH;
          if (Math.abs(d) > 0.5) el.scrollTop = prevTop + d;
        }
      };
      requestAnimationFrame(() => {
        apply();
        requestAnimationFrame(apply);
      });
      window.setTimeout(apply, 160);
    };
    try {
      const st = useSessionStore.getState();
      const d = st.currentId ? st.details[st.currentId] : undefined;
      if (d?.events_has_earlier) {
        if (await st.loadEarlierEvents()) restoreAnchor();
        return;
      }
      if (renderStartRef.current > 0) {
        setExpanded((s) => s + 1);
        restoreAnchor();
      }
    } finally {
      loadingEarlierRef.current = false;
    }
  }, [bodyRef]);

  const [showJumpDown, setShowJumpDown] = useState(false);
  const onBodyScroll = () => {
    const el = bodyRef.current;
    if (!el) return;
    const dist = el.scrollHeight - el.scrollTop - el.clientHeight;
    if (dist <= NEAR_BOTTOM_PX) {
      // 回到底部：恢复贴底（内容变矮被浏览器夹紧也落在这里，贴底状态不变）
      if (!stickRef.current) {
        stickRef.current = true;
        settle();
      }
    } else if (el.scrollTop < lastSetRef.current - 4) {
      // 比我们写入的位置更靠上，且不在底部 ⇒ 用户拖滚动条/键盘/惯性回看
      stickRef.current = false;
      cancelChase();
    }
    setShowJumpDown(dist > 320);
  };

  // 内容/视口任何变化 → 结算（RO 在布局后、绘制前触发，写 scrollTop 不会等下一帧）
  useEffect(() => {
    const flow = flowRef.current;
    const body = bodyRef.current;
    if (!flow || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(() => settle());
    ro.observe(flow);
    if (body) ro.observe(body);
    settle();

    // ---- 用户意图解除贴底（只有这些操作会松开吸底）----
    const onWheel = (e: WheelEvent) => {
      if (e.ctrlKey || e.deltaY >= 0) return;
      if (body && insideInnerScroller(e.target, body)) return; // 内部小窗自己滚，不算主容器
      stickRef.current = false;
      releaseChase();
    };
    let touchY = 0;
    const releaseChase = () => {
      cancelChase();
    };
    const onTouchStart = (e: TouchEvent) => {
      touchY = e.touches[0]?.clientY ?? 0;
    };
    const onTouchMove = (e: TouchEvent) => {
      if (body && insideInnerScroller(e.target, body)) return;
      const y = e.touches[0]?.clientY ?? 0;
      if (y > touchY + 2) {
        stickRef.current = false; // 手指下移 ⇒ 内容上滚（回看历史）
        releaseChase();
      }
      touchY = y;
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey) return;
      const t = e.target as HTMLElement | null;
      if (
        t &&
        typeof t.closest === 'function' &&
        t.closest('input, textarea, select, [contenteditable="true"]')
      ) {
        return;
      }
      const up =
        e.key === 'ArrowUp' ||
        e.key === 'PageUp' ||
        e.key === 'Home' ||
        (e.key === ' ' && e.shiftKey);
      if (up) {
        stickRef.current = false;
        releaseChase();
      }
    };
    if (body) {
      body.addEventListener('wheel', onWheel, { passive: true });
      body.addEventListener('touchstart', onTouchStart, { passive: true });
      body.addEventListener('touchmove', onTouchMove, { passive: true });
    }
    window.addEventListener('keydown', onKeyDown);
    return () => {
      ro.disconnect();
      cancelChase();
      if (body) {
        body.removeEventListener('wheel', onWheel);
        body.removeEventListener('touchstart', onTouchStart);
        body.removeEventListener('touchmove', onTouchMove);
      }
      window.removeEventListener('keydown', onKeyDown);
    };
  }, []);

  // live 状态 / 条目数变化也结算一次（个别内容替换高度不变时 RO 不触发）
  useEffect(() => {
    const was = prevLiveRef.current;
    const now = !!live;
    prevLiveRef.current = now;
    if (was && !now) smoothUntilRef.current = performance.now() + 1200;
    settle();
  }, [live, items.length]);

  const resetScrollState = () => {
    setShowJumpDown(false);
    cancelChase();
    smoothUntilRef.current = 0;
    pendingAnchorRef.current = false;
    anchorRef.current = null;
    stickRef.current = true;
    applyPad(0);
    lastSetRef.current = -1;
  };

  const jumpToBottom = (immediate = false) => {
    cancelChase();
    anchorRef.current = null;
    pendingAnchorRef.current = false;
    stickRef.current = true;
    applyPad(0);
    const el = bodyRef.current;
    if (!el) return;
    const max = Math.max(0, el.scrollHeight - el.clientHeight);
    if (immediate || prefersReducedMotion()) {
      el.scrollTop = max;
      lastSetRef.current = el.scrollTop;
      return;
    }
    el.scrollTo({ top: max, behavior: 'smooth' });
  };

  return {
    stickRef,
    requestAnchor,
    renderStart,
    visibleItems,
    loadEarlier,
    ensureIndexVisible,
    onBodyScroll,
    showJumpDown,
    resetScrollState,
    jumpToBottom,
  };
}
