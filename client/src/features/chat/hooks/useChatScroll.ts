import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { RefObject } from 'react';
import type { Round } from '../store/chatStore';
import { useSessionStore } from '../../sessions/store/sessionStore';

// The panel keeps the newest RENDER_WINDOW items mounted; "load earlier" grows
const RENDER_WINDOW = 60;

// ── 滚动：固定阅读位 + 翻页上滚（容器模型 v2，2026-12-16 晚）──────────────────
// 规则只有三条：
//  1) **内容从固定位置往下长**：流式输出/工具卡落版/答案增长时 scrollTop 不动；
//     内容在视口里自己向下铺，读者视线不被打扰（不再每帧把整屏往上顶）。
//  2) **折叠只收上方、不滚动**：内容变矮（推理收起 / 收尾折叠）一律不改 scrollTop——
//     折痕标题留在原位，下面的内容被「吸」上去填满空位；绝不把上方内容往下推。
//     预留高度按「稳定位置 + 视口高」封顶（≤ 旧总高）：只补防 scrollTop 被夹紧真正需要
//     的量；折叠点在视口外（用户上滚回看）时不补，免得内容底下躺一大片隐形空白。
//  2b) **回放窗口内的收缩不预留**：切会话/首载的重放会把展开态思考窗、live 轮换成收起的
//     归档态 —— 用户没见过展开态，谈不上保折痕；此时按旧总高预留 + 贴底钉住会让视口
//     整屏悬在补白里（内容全在屏幕上方），就是「切回运行中任务一片空白」的根因。
//     重放窗口内收缩一律让贴底分支直接落到真实底部。
//  3) **尾边一过安全线就缓慢跟随**：内容底边越过视口底部上方安全线（底部 64px 内边距之前）
//     约 12px 就缓入缓出上滚同一距离（短距离 0.16s 起、长距离最多 1.15s），不攒到 2/3 屏——
//     否则运行中/思考折叠后新回答会在输入框上方的缓冲带里被裁掉一大截，看起来"没自动滚"。
//     因此滚动是连续的慢速跟随，而不会整屏瞬移；只有用户主动上滚才暂停。
// 另外：发送时新提问锚在视口上 1/3（不够长用尾部留白补，随内容长高自然归零）；
// **任务收尾后恢复旧观感**：折叠动画跑完（约 0.7s）清掉折叠预留的底部空白（heightFloor），
// 贴底状态下滑到真正的答复末尾——不会滚完还留一大片可滚的空白；之后手动收起/展开过程
// 也不再重新撑出空白（roundEndedRef），只有用户主动上回看才不打扰其视线。
// 只有用户意图（向上滚轮/触摸下滑/↑PgUp Home/上拖滚动条）会暂停自动翻页，滚回底部恢复；
// 「加载更早」显式点按钮，按首条可见消息锚定，不自动加载。
const NEAR_BOTTOM_PX = 8;
const ANCHOR_RATIO = 1 / 3;
// 尾边跟随触发：内容底边越过安全线（视口底 − 底部内边距）超过这么多像素就开始缓动跟随。
// 安全线以下还有 body 的 64px padding 缓冲，所以 12px 触发时正文离输入框仍有约 52px，不会被盖住。
const PAGE_MIN_TRIGGER = 12;
const PAGE_ANIM_MIN_MS = 160;
const PAGE_ANIM_BASE_MS = 140;
const PAGE_ANIM_MAX_MS = 1150;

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
  /** 自动跟随（翻页）开关：仅用户主动往上滚会关，滚回底部恢复。 */
  const stickRef = useRef(true);
  /** 初始载入 / 重放期间直接贴底（不触发翻页动画）；发消息、live 起来或载入窗口结束即结束。 */
  const snapRef = useRef(true);
  /** 载入期贴底的截止时间：历史回放结束后自动回到「固定阅读位 + 翻页」规则，避免看老会话时永远贴底。 */
  const snapUntilRef = useRef(0);
  /** 切换会话后的硬贴底：内容可能晚几百毫秒才重放完，期间任何 settle 都直接贴到最底，
   *  直到当前会话真的渲染出条目；避免停留在旧会话底部的空白 padding 或新会话顶部。 */
  const hardSnapRef = useRef(false);
  /** 发送锚点：新提问停在的 scrollTop（文档坐标）。null = 无留白。 */
  const anchorRef = useRef<number | null>(null);
  /** 当前加在 .chat-flow 上的尾部留白（唯一改 padding 的地方）。 */
  const padRef = useRef(0);
  const lastSetRef = useRef(-1);
  /** 折叠前的稳定 scrollTop（含用户手动滚到的位置）：折叠被浏览器夹紧后按它还原。 */
  const lastTopRef = useRef(-1);
  const pendingAnchorRef = useRef(false);
  /** 上一次结算时的自然内容高度（不含尾部留白）：判增减用。 */
  const lastNaturalRef = useRef(-1);
  /**
   * 折叠预留的尾部高度地板（总 scrollHeight，含留白）：内容变矮时把 scrollHeight 撑回原值，
   * 浏览器就不再夹紧 scrollTop —— 折痕/上方内容钉在原位，下方内容向上补位，空白留在底部
   * （新内容往下长时自动填掉）；随内容长高自然归零，不做整体清除、不产生回跳。
   */
  const heightFloorRef = useRef(0);
  /** 本轮已收尾归位：之后的手动展开/收起（shrank）不再预留底部空白（否则一折就留一大片）。 */
  const roundEndedRef = useRef(false);

  // 翻页滑行
  const revealTimerRef = useRef(0);
  const glideRafRef = useRef(0);
  const glideFromRef = useRef(0);
  const glideToRef = useRef(0);
  const glideT0Ref = useRef(0);
  const glideDurRef = useRef(0);

  const cancelGlide = () => {
    if (glideRafRef.current) {
      cancelAnimationFrame(glideRafRef.current);
      glideRafRef.current = 0;
    }
  };

  const applyPad = (pad: number) => {
    padRef.current = pad;
    const f = flowRef.current;
    if (!f) return;
    const v = pad > 0.5 ? `${Math.round(pad * 10) / 10}px` : '';
    if (f.style.paddingBottom !== v) f.style.paddingBottom = v;
  };

  /** 缓动跟随：从当前 scrollTop 缓入缓出上滚 `roll` px（短距离快起、长距离慢收，卡底不出白）。 */
  const startGlide = (el: HTMLDivElement, roll: number) => {
    cancelGlide();
    const start = el.scrollTop;
    const max = Math.max(0, el.scrollHeight - el.clientHeight);
    const end = Math.min(max, start + roll);
    if (end - start < 4) return;
    const rollPx = end - start;
    const dur = Math.min(
      PAGE_ANIM_MAX_MS,
      Math.max(PAGE_ANIM_MIN_MS, Math.round(PAGE_ANIM_BASE_MS + rollPx * 2.0)),
    );
    glideFromRef.current = start;
    glideToRef.current = end;
    glideT0Ref.current = performance.now();
    glideDurRef.current = dur;
    const step = (now: number) => {
      const e = bodyRef.current;
      if (!e || !stickRef.current) {
        glideRafRef.current = 0;
        return;
      }
      const t = Math.min(1, (now - glideT0Ref.current) / glideDurRef.current);
      const ease = t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2;
      const maxNow = Math.max(0, e.scrollHeight - e.clientHeight);
      const pos = Math.min(
        glideFromRef.current + (glideToRef.current - glideFromRef.current) * ease,
        maxNow,
      );
      if (Math.abs(pos - e.scrollTop) > 0.3) e.scrollTop = pos;
      lastSetRef.current = e.scrollTop;
      lastTopRef.current = e.scrollTop;
      if (t < 1) {
        glideRafRef.current = requestAnimationFrame(step);
      } else {
        glideRafRef.current = 0;
        lastNaturalRef.current = e.scrollHeight - padRef.current;
        maybePageRoll(); // 滑行途中新内容又越过安全线 ⇒ 接着追下一段
      }
    };
    glideRafRef.current = requestAnimationFrame(step);
  };

  /** 轮次结束：把最后那一截还没翻上来尾巴慢慢滚出来（用户没上滚时）。 */
  const revealTail = () => {
    const el = bodyRef.current;
    if (!el || !stickRef.current || glideRafRef.current || snapRef.current) return;
    const H = el.clientHeight;
    if (H <= 0) return;
    const pad = padRef.current;
    const natural = el.scrollHeight - pad;
    const pb = parseFloat(getComputedStyle(el).paddingBottom) || 0;
    let contentBottomDoc = natural - pb;
    const flow = flowRef.current;
    if (flow) {
      const br = el.getBoundingClientRect();
      const fr = flow.getBoundingClientRect();
      contentBottomDoc = el.scrollTop + (fr.bottom - br.top) - pad;
    }
    const hidden = contentBottomDoc - (el.scrollTop + H - pb);
    if (hidden > 12) startGlide(el, hidden);
  };

  /**
   * 本轮收尾（折叠动画已跑完）：清掉 heightFloor 预留的大片底部空白，只保留发送锚点仍需要的
   * 部分（长会话为 0）；仍贴底就滑到答复真正末尾（沿用 revealTail 的缓动），恢复旧观感。
   * 用户已上滚回看（!stick）时只清空白，不动其 scrollTop。
   */
  const finishRound = () => {
    const el = bodyRef.current;
    roundEndedRef.current = true;
    if (!el) return;
    cancelGlide();
    heightFloorRef.current = 0;
    const H = el.clientHeight;
    if (H > 0) {
      const natural = el.scrollHeight - padRef.current;
      const A = anchorRef.current;
      const needPad = A != null ? Math.max(0, A + H - natural) : 0;
      if (Math.abs(needPad - padRef.current) > 0.5) applyPad(needPad);
      // 读一次 scrollHeight 触发重排，确保下面的坐标与夹紧后的 scrollTop 一致
      const max = Math.max(0, el.scrollHeight - H);
      if (stickRef.current && el.scrollTop > max) {
        el.scrollTop = max;
        lastSetRef.current = max;
        lastTopRef.current = max;
      }
      lastNaturalRef.current = el.scrollHeight - padRef.current;
    }
    if (!stickRef.current) return;
    revealTail();
  };

  /** 内容底边越过安全线？越过就缓慢上滚追上（滑行途中/非自动/停靠中不触发）。 */
  const maybePageRoll = () => {
    const el = bodyRef.current;
    if (!el || !stickRef.current || glideRafRef.current || snapRef.current) return;
    const H = el.clientHeight;
    if (H <= 0) return;
    const pad = padRef.current;
    const natural = el.scrollHeight - pad;
    const pb = parseFloat(getComputedStyle(el).paddingBottom) || 0;
    let contentBottomDoc = natural - pb;
    const flow = flowRef.current;
    if (flow) {
      const br = el.getBoundingClientRect();
      const fr = flow.getBoundingClientRect();
      contentBottomDoc = el.scrollTop + (fr.bottom - br.top) - pad;
    }
    const hidden = contentBottomDoc - (el.scrollTop + H - pb);
    if (hidden < PAGE_MIN_TRIGGER) return; // 还在安全区内：原地继续往下长
    if (prefersReducedMotion()) {
      const max = Math.max(0, el.scrollHeight - H);
      el.scrollTop = Math.min(max, el.scrollTop + hidden);
      lastSetRef.current = el.scrollTop;
      lastTopRef.current = el.scrollTop;
    } else {
      startGlide(el, hidden);
    }
  };

  /**
   * 唯一结算入口。RO 在布局后、绘制前调用：
   *  - 锚点留白按「A + H − 自然高度」保持；
   *  - 自然高度变矮（折叠）→ 只记新高度，**不动 scrollTop**（上方内容不往下滚）；
   *  - 自然高度变高（流式/落版）→ 底边越过安全线就缓动上滚跟随，否则原地往下长。
   */
  const settle = () => {
    const el = bodyRef.current;
    if (!el) return;
    const H = el.clientHeight;
    if (H <= 0) {
      lastNaturalRef.current = el.scrollHeight - padRef.current;
      return;
    }
    // ── 1) 量自然高度（不含尾部留白，留白只在 flow 末尾，不影响前面内容坐标）──
    const padOld = padRef.current;
    const natural = el.scrollHeight - padOld;
    const prev = lastNaturalRef.current;
    const grew = prev >= 0 && natural > prev + 0.5;
    const shrank = prev >= 0 && natural < prev - 0.5;
    lastNaturalRef.current = natural;
    // ── 2) 折叠：把总高度地板抬到折叠前，靠底部留白顶住 scrollHeight（scrollTop 不被夹紧）──
    // 仅运行中/收尾折叠动画期间、且用户亲眼见过展开态时保留；收尾归位后用户手动收起
    // 过程不再撑空白。
    // 切会话/首载的回放窗口（snapRef）里发生的收缩是重放产物：重放把展开态的思考窗、
    // live 轮换成收起的归档轮 —— 用户没见过展开态，谈不上「保折痕」。此时若仍按旧总高
    // 预留，snap 的贴底分支会把 scrollTop 钉在旧总高的最大值上，视口整屏悬在留白里
    // （内容全在屏幕上方）—— 这正是「切回运行中任务就是一大片空白」的根因。
    if (shrank && prev >= 0 && !roundEndedRef.current && !hardSnapRef.current && !snapRef.current) {
      // 预留只补「防 scrollTop 被夹紧」真正需要的量：稳定位置 + 视口高（≤ 旧总高）。
      // 用户上滚回看时折叠点在视口外，本就不需要补满整个旧总高，否则多出的补白
      // 会一直躺在内容底下，之后往下滚就撞见一大片空白。
      const floorWant = lastTopRef.current >= 0
        ? Math.min(prev + padOld, lastTopRef.current + H)
        : prev + padOld;
      heightFloorRef.current = Math.max(heightFloorRef.current, floorWant);
    }
    // ── 3) 尾部留白 = max(发送锚点需要, 折叠预留地板) − 自然高度 ──
    const A = anchorRef.current;
    const targetTotal = Math.max(
      A != null ? A + H : 0,
      heightFloorRef.current,
    );
    const needPad = Math.max(0, targetTotal - natural);
    if (Math.abs(needPad - padOld) > 0.5) applyPad(needPad);

    if (snapRef.current) {
      if (hardSnapRef.current) {
        // 切会话后的硬贴底不按时间过期：异步重放多久就等多久，内容一到立刻贴到真实底部。
        if (stickRef.current) {
          const max = Math.max(0, el.scrollHeight - H);
          if (Math.abs(el.scrollTop - max) > 0.5) el.scrollTop = max;
          lastSetRef.current = el.scrollTop;
          lastTopRef.current = el.scrollTop;
          if (itemsLenRef.current > 0) {
            hardSnapRef.current = false;
            snapUntilRef.current = performance.now() + 1200;
          }
        }
        return;
      }
      if (performance.now() >= snapUntilRef.current) {
        snapRef.current = false; // 载入期结束：后续增长走下面的翻页规则
        // 过期这一帧仍属于「贴底期」：先按当前实际高度贴一次底 —— 这一帧的内容增长
        // 已经写进 lastNaturalRef，若直接 return，下一帧 grew=false 就再也不会跟随，
        // 表现为「重启/切回来后最后一条回复长出来了，但视图停在上面没滚到」。
        // 同时也不能在过期帧走 shrank 分支按旧位置预留（旧高度是 snap 期的，会撑空白）。
        if (stickRef.current) {
          const max = Math.max(0, el.scrollHeight - H);
          if (Math.abs(el.scrollTop - max) > 0.5) el.scrollTop = max;
          lastSetRef.current = el.scrollTop;
          lastTopRef.current = el.scrollTop;
        }
        return;
      } else {
        if (stickRef.current) {
          const max = Math.max(0, el.scrollHeight - H);
          if (Math.abs(el.scrollTop - max) > 0.5) el.scrollTop = max;
          lastSetRef.current = el.scrollTop;
          lastTopRef.current = el.scrollTop;
        }
        return;
      }
    }
    if (shrank) {
      // 折叠不滚动：尾部留白把 scrollHeight 撑回原值后，按折叠前的稳定位置还原 scrollTop
      // （布局变矮那一瞬浏览器可能已经把 scrollTop 夹紧，这里拉回来）；
      // 折痕标题钉在原屏幕位置，下面的内容向上补位，空白留在底部等新内容往下长。
      if (glideRafRef.current) cancelGlide();
      const want = lastTopRef.current;
      if (want >= 0) {
        const maxNow = Math.max(0, el.scrollHeight - H);
        const target = Math.min(want, maxNow);
        if (Math.abs(el.scrollTop - target) > 0.5) el.scrollTop = target;
      }
      lastSetRef.current = el.scrollTop;
      lastTopRef.current = el.scrollTop;
      return;
    }
    if (!stickRef.current || glideRafRef.current || !grew) return;
    maybePageRoll();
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
    heightFloorRef.current = 0; // 新一轮发送：清掉上一轮的折叠预留
    roundEndedRef.current = false; // 新一轮开始：恢复折叠留位（直到本轮收尾归位）
    applyPad(0);
    const base = el.scrollHeight;
    const need = Math.max(0, A + el.clientHeight - base);
    applyPad(need);
    anchorRef.current = A;
    stickRef.current = true;
    snapRef.current = false;
    cancelGlide();
    const max = Math.max(0, el.scrollHeight - el.clientHeight);
    el.scrollTop = Math.min(A, max);
    lastSetRef.current = el.scrollTop;
    lastTopRef.current = el.scrollTop;
    lastNaturalRef.current = el.scrollHeight - padRef.current;
    return true;
  };

  /** 发给 ChatView：本轮发送后调用；等新气泡挂到 DOM 的下一帧由 layout effect 落锚。 */
  const requestAnchor = useCallback(() => {
    pendingAnchorRef.current = true;
    snapRef.current = false;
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
    // 回看历史：先暂停自动翻页，由下面的锚点还原接管位置
    stickRef.current = false;
    snapRef.current = false;
    cancelGlide();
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
        lastSetRef.current = el.scrollTop;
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
    const max = Math.max(0, el.scrollHeight - el.clientHeight);
    const dist = max - el.scrollTop;
    if (dist <= NEAR_BOTTOM_PX) {
      // 滚回最底：恢复自动跟随（内容越过安全线就缓动跟随）
      if (!stickRef.current) {
        stickRef.current = true;
        snapRef.current = false;
      }
    } else if (!glideRafRef.current && el.scrollTop < lastSetRef.current - 2) {
      // 比我们写入的位置更靠上 ⇒ 用户主动上滚回看：暂停自动翻页
      stickRef.current = false;
      snapRef.current = false;
      hardSnapRef.current = false;
      cancelGlide();
    }
    // 稳定位置只在「前进/程序滚动/用户上滚」时记录；折叠被浏览器临时夹紧（dist=0 但比上次写入小）
    // 不能覆盖它，否则 RO 还原时找不回折叠前的位置
    if (!stickRef.current || glideRafRef.current || el.scrollTop >= lastSetRef.current - 0.5) {
      lastTopRef.current = el.scrollTop;
    }
    setShowJumpDown(dist > 320);
  };

  useEffect(() => {
    const flow = flowRef.current;
    const body = bodyRef.current;
    if (!flow || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(() => settle());
    ro.observe(flow);
    if (body) ro.observe(body);
    settle();

    // ---- 只有用户意图能解除自动翻页 ----
    const onWheel = (e: WheelEvent) => {
      if (e.ctrlKey || e.deltaY >= 0) return;
      if (body && insideInnerScroller(e.target, body)) return; // 内部小窗自己滚，不算主容器
      stickRef.current = false;
      snapRef.current = false;
      hardSnapRef.current = false;
      cancelGlide();
    };
    let touchY = 0;
    const onTouchStart = (e: TouchEvent) => {
      touchY = e.touches[0]?.clientY ?? 0;
    };
    const onTouchMove = (e: TouchEvent) => {
      if (body && insideInnerScroller(e.target, body)) return;
      const y = e.touches[0]?.clientY ?? 0;
      if (y > touchY + 2) {
        stickRef.current = false; // 手指下移 ⇒ 内容上滚（回看历史）
        snapRef.current = false;
        hardSnapRef.current = false;
        cancelGlide();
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
        snapRef.current = false;
        hardSnapRef.current = false;
        cancelGlide();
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
      cancelGlide();
      if (body) {
        body.removeEventListener('wheel', onWheel);
        body.removeEventListener('touchstart', onTouchStart);
        body.removeEventListener('touchmove', onTouchMove);
      }
      window.removeEventListener('keydown', onKeyDown);
      clearTimeout(revealTimerRef.current);
      revealTimerRef.current = 0;
    };
  }, []);

  // live 起来 ⇒ 结束载入期贴底（载入已完成）；条目数变化也结算一次
  const prevLiveRef = useRef(!!live);
  useEffect(() => {
    const now = !!live;
    if (now && !prevLiveRef.current) {
      // 切到一个本来就在跑的会话：live 会在详情重放后出现，此时不能把硬贴底关掉。
      if (!hardSnapRef.current) snapRef.current = false;
      roundEndedRef.current = false;
      clearTimeout(revealTimerRef.current);
      revealTimerRef.current = 0;
      cancelGlide();
      const el = bodyRef.current;
      lastNaturalRef.current = el ? el.scrollHeight - padRef.current : -1;
    }
    if (!now && prevLiveRef.current) {
      // 收尾折叠动画最长约 670ms（40 帧 × 16.7ms）；等它收完再清掉折叠预留的空白并把
      // 结尾藏出底部的那一截慢慢翻出来（收尾后不再留下可滚的大片空白）。
      clearTimeout(revealTimerRef.current);
      revealTimerRef.current = window.setTimeout(() => {
        revealTimerRef.current = 0;
        finishRound();
      }, 760);
    }
    prevLiveRef.current = now;
    settle();
  }, [live, items.length]);

  const resetScrollState = () => {
    setShowJumpDown(false);
    clearTimeout(revealTimerRef.current);
    revealTimerRef.current = 0;
    pendingAnchorRef.current = false;
    anchorRef.current = null;
    stickRef.current = true;
    snapRef.current = true;
    hardSnapRef.current = true;
    snapUntilRef.current = performance.now() + 15000;
    cancelGlide();
    clearTimeout(revealTimerRef.current);
    revealTimerRef.current = 0;
    heightFloorRef.current = 0;
    roundEndedRef.current = !live;
    applyPad(0);
    lastSetRef.current = -1;
    lastTopRef.current = -1;
    lastNaturalRef.current = -1;
  };

  const jumpToBottom = (immediate = false) => {
    clearTimeout(revealTimerRef.current);
    revealTimerRef.current = 0;
    cancelGlide();
    anchorRef.current = null;
    pendingAnchorRef.current = false;
    stickRef.current = true;
    snapRef.current = false;
    hardSnapRef.current = false;
    heightFloorRef.current = 0;
    if (!live) roundEndedRef.current = true;
    applyPad(0);
    const el = bodyRef.current;
    if (!el) return;
    const max = Math.max(0, el.scrollHeight - el.clientHeight);
    if (immediate || prefersReducedMotion()) {
      el.scrollTop = max;
      lastSetRef.current = el.scrollTop;
      lastTopRef.current = el.scrollTop;
    } else {
      el.scrollTo({ top: max, behavior: 'smooth' });
      lastSetRef.current = el.scrollTop;
      lastTopRef.current = el.scrollTop;
    }
    lastNaturalRef.current = el.scrollHeight - padRef.current;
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
