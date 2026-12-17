import { Fragment, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useEffectiveModel, useSettings } from '../store/settingsStore';
import { useSessionStore } from '../../sessions/store/sessionStore';
import { Icon } from '../../../shared/ui/icons';
import { useTextMenu } from '../../../shared/ui/TextContextMenu';
import { prettyModel } from '../../../shared/lib/format';
import { isPeakNow, peakWindowsText } from '../../../shared/lib/pricing';
import { t } from '../../../shared/i18n';
import { ModelDetailCard } from './ModelDetailCard';
import type { ModelLabel, ProviderInfo } from '../../../services/contracts';
import './model-picker.css';

/** Right-edge clamp for the portaled menu; CSS `min-width` is 280. */
const MENU_CLAMP_W = 288;
/** Hover card width + the gap it keeps from the menu edge. */
const CARD_W = 300;
const CARD_GAP = 10;
/** The search row only earns its space once the list is long enough to need it. */
const SEARCH_FROM = 7;

export function ModelPicker() {
  // Single source of truth: session model first, global default as fallback.
  const currentId = useSessionStore((s) => s.currentId);
  const { model } = useEffectiveModel();
  const models = useSettings((s) => s.models);
  const modelLabels = useSettings((s) => s.modelLabels);
  const providers = useSettings((s) => s.providers);
  const providerHasKey = useSettings((s) => s.providerHasKey);
  const glmReady = useSettings((s) => s.glmReady);
  const switchModel = useSettings((s) => s.switchModel);
  const modelEfforts = useSettings((s) => s.modelEfforts);
  const setModelEffort = useSettings((s) => s.setModelEffort);
  const pricingNow = useSettings((s) => s.backend?.pricing_now ?? null);

  const { textMenu, openTextMenu } = useTextMenu();
  const [open, setOpen] = useState(false);
  /** Hovered model: the card follows the pointer, the row is only a preview. */
  const [hoverFor, setHoverFor] = useState<string | null>(null);
  /** Clicked model: the card stays for it after the pointer leaves the menu. */
  const [pinnedFor, setPinnedFor] = useState<string | null>(null);
  const [cardPos, setCardPos] = useState<{ left: number; top: number } | null>(null);
  const [anchor, setAnchor] = useState<DOMRect | null>(null);
  const [pendingKey, setPendingKey] = useState<string | null>(null);
  const [keyInput, setKeyInput] = useState('');
  const [err, setErr] = useState<string | null>(null);
  const [switching, setSwitching] = useState(false);
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const chipRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const cardRef = useRef<HTMLDivElement>(null);
  const hoverElRef = useRef<HTMLElement | null>(null);
  const hideTimer = useRef<number | null>(null);

  const all = models.length ? models : [model];

  // Groups come from the backend provider archive (providers/*.json), so adding a
  // vendor needs no change here. Empty archive (backend down) degrades to one group.
  const groups: Array<{ key: string; name: string; ids: string[] }> = useMemo(() => {
    if (!providers.length) return [{ key: '__all__', name: '', ids: all }];
    const known = new Set(providers.flatMap((p) => p.models.map((m) => m.id)));
    const gs = providers
      .map((p) => ({ key: p.id, name: p.name || p.id, ids: p.models.map((m) => m.id) }))
      .filter((g) => g.ids.length > 0);
    const rest = all.filter((m) => !known.has(m));
    if (rest.length) gs.push({ key: '__other__', name: t('其他'), ids: rest });
    return gs;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [providers, models, model]);

  // Provider that owns this model, per the archive; null when unknown.
  const providerOf = (id: string): ProviderInfo | null =>
    providers.find((p) => p.models.some((m) => m.id === id)) ?? null;

  const specOf = (id: string): ModelLabel | null =>
    providerOf(id)?.models.find((m) => m.id === id) ?? null;

  // Colour cue only - never a routing decision. New vendors share the brand colour.
  const dotClass = (id: string) => (providerOf(id)?.id === 'glm' ? 'glm' : 'ds');

  // Does this model's provider still need a key? Without an archive, fall back to glmReady.
  const needsKey = (id: string): boolean => {
    const p = providerOf(id);
    if (!p) return id.startsWith('glm') && !glmReady;
    return !providerHasKey[p.id];
  };

  const pendingProvider = providers.find((p) => p.models.some((m) => m.id === pendingKey));

  // Search narrows the list; the keyboard walks what is left.
  const q = query.trim().toLowerCase();
  const filtered = useMemo(
    () =>
      groups
        .map((g) => ({
          ...g,
          ids: q
            ? g.ids.filter((id) => {
                const name = prettyModel(id, modelLabels).toLowerCase();
                return name.includes(q) || id.toLowerCase().includes(q);
              })
            : g.ids,
        }))
        .filter((g) => g.ids.length > 0),
    [groups, q, modelLabels],
  );
  const flatIds = filtered.flatMap((g) => g.ids);

  const close = () => {
    setOpen(false);
    setPendingKey(null);
    setKeyInput('');
    setErr(null);
    setHoverFor(null);
    setPinnedFor(null);
    setCardPos(null);
    setQuery('');
  };

  // The card must survive the gap between the menu and the card itself: the pointer
  // leaves the menu a moment before it reaches the card, so the hide is delayed and
  // cancelled when the pointer enters the card.
  const scheduleHide = () => {
    if (hideTimer.current) window.clearTimeout(hideTimer.current);
    hideTimer.current = window.setTimeout(() => {
      setHoverFor(null);
      hideTimer.current = null;
    }, 160);
  };
  const cancelHide = () => {
    if (hideTimer.current) {
      window.clearTimeout(hideTimer.current);
      hideTimer.current = null;
    }
  };

  useEffect(() => () => { if (hideTimer.current) window.clearTimeout(hideTimer.current); }, []);

  async function doSwitch(m: string, key?: string) {
    setErr(null);
    setSwitching(true);
    try {
      // Send the session id: the server writes only this session's row and leaves the
      // global default alone (that default is what never-picked sessions fall back to).
      await switchModel(m, key, currentId ?? undefined);
      setPendingKey(null);
      setPinnedFor(m);
    } catch (e) {
      setErr((e as Error).message || t('切换失败'));
    } finally {
      setSwitching(false);
    }
  }

  function pick(m: string) {
    if (m === model) {
      setPinnedFor(m);
      return;
    }
    if (needsKey(m)) {
      setPendingKey(m);
      setErr(null);
      return;
    }
    void doSwitch(m);
  }

  // The document listener is registered once per open, so it reads the live list and
  // the live picker through refs instead of closing over the values of that render.
  const flatIdsRef = useRef(flatIds);
  flatIdsRef.current = flatIds;
  const pickRef = useRef(pick);
  pickRef.current = pick;

  useEffect(() => {
    if (!open) return;
    // Menu is portaled to body so the input box's overflow:hidden cannot clip it.
    // That also means menu and chip no longer share a DOM subtree, so outside-click
    // is matched via closest() on both rather than container containment.
    const onDoc = (e: MouseEvent) => {
      const el = e.target as HTMLElement | null;
      if (el?.closest('.model-menu') || el?.closest('.model-chip') || el?.closest('.model-detail')) return;
      close();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        close();
        return;
      }
      const el = e.target as HTMLElement | null;
      const inField = !!el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.isContentEditable);
      const inMenu = !!el?.closest('.model-menu');
      // The chat textarea keeps its own arrow keys; only the menu's own field is taken over.
      if (inField && !inMenu) return;
      const ids = flatIdsRef.current;
      if (!ids.length) return;
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        setActive((i) => (i + 1) % ids.length);
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        setActive((i) => (i - 1 + ids.length) % ids.length);
      } else if (e.key === 'Enter' && !inField) {
        e.preventDefault();
        pickRef.current(ids[active % ids.length]);
      }
    };
    const onResize = () => {
      const r = chipRef.current?.getBoundingClientRect();
      if (r) setAnchor(r);
    };
    document.addEventListener('mousedown', onDoc);
    document.addEventListener('keydown', onKey);
    window.addEventListener('resize', onResize);
    return () => {
      document.removeEventListener('mousedown', onDoc);
      document.removeEventListener('keydown', onKey);
      window.removeEventListener('resize', onResize);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, active]);

  /** The hovered row drives the card: it floats next to the menu, on the left when there is room. */
  const positionCard = (el: HTMLElement) => {
    const r = el.getBoundingClientRect();
    const menuRect = menuRef.current?.getBoundingClientRect();
    const right = menuRect ? menuRect.right + CARD_GAP : r.right + CARD_GAP;
    const left = menuRect && menuRect.left - CARD_W - CARD_GAP >= 8 ? menuRect.left - CARD_W - CARD_GAP : right;
    const top = r.top - 8;
    setCardPos((p) => (p && p.left === left && Math.abs(p.top - top) < 0.5 ? p : { left, top }));
  };

  const showCardFor = (m: string, el: HTMLElement) => {
    cancelHide();
    hoverElRef.current = el;
    positionCard(el);
    setHoverFor(m);
  };

  // Keep the card inside the viewport: its height is only known after it renders.
  useLayoutEffect(() => {
    if (!cardPos || !cardRef.current) return;
    const h = cardRef.current.offsetHeight;
    const maxTop = window.innerHeight - h - 10;
    if (cardPos.top > maxTop) setCardPos((p) => (p ? { ...p, top: Math.max(10, maxTop) } : p));
  }, [cardPos, hoverFor]);

  const pickActive = () => {
    const id = flatIds[active];
    if (id) pick(id);
  };

  const detailFor = hoverFor ?? pinnedFor;
  const detailProvider = detailFor ? providerOf(detailFor) : null;
  const detailSpec = detailFor ? specOf(detailFor) : null;
  const peak = isPeakNow(pricingNow?.schedule);
  const peakMultiplier = pricingNow?.schedule?.multiplier ?? pricingNow?.multiplier ?? 1;

  const renderItem = (m: string) => (
    <button
      key={m}
      className={`model-item${m === model ? ' active' : ''}${flatIds[active] === m ? ' focused' : ''}`}
      onClick={() => pick(m)}
      onMouseEnter={(e) => showCardFor(m, e.currentTarget)}
      disabled={switching}
    >
      <span className={`model-dot ${dotClass(m)}`} />
      <span className="model-item-name">{prettyModel(m, modelLabels)}</span>
      {needsKey(m) && <span className="model-item-badge">{t('需 Key')}</span>}
      {modelEfforts[m] && <span className="model-item-effort">{modelEfforts[m]}</span>}
      {m === model && <Icon name="check" size={13} className="model-item-check" />}
    </button>
  );

  return (
    <div className="model-picker">
      <button
        ref={chipRef}
        className="input-tool-chip model-chip"
        onClick={() => {
          if (open) {
            close();
            return;
          }
          const r = chipRef.current?.getBoundingClientRect();
          if (!r) return;
          setAnchor(r);
          setOpen(true);
          setActive(Math.max(0, flatIds.indexOf(model)));
        }}
        title={t('切换模型')}
        disabled={switching}
        onContextMenu={(e) => openTextMenu(e, [
          { label: '复制模型 ID', icon: 'copy', run: () => void navigator.clipboard.writeText(model) },
          {
            label: '复制显示名称', icon: 'doc',
            run: () => void navigator.clipboard.writeText(prettyModel(model, modelLabels)),
          },
          { label: '打开模型列表', icon: 'list', separatorBefore: true, run: () => {
            const r = chipRef.current?.getBoundingClientRect();
            if (!r) return;
            setAnchor(r); setOpen(true); setActive(Math.max(0, flatIds.indexOf(model)));
          } },
        ])}
      >
        <span className={`model-dot ${dotClass(model)}`} />
        <span className="chip-model-name">{prettyModel(model, modelLabels)}</span>
        <Icon name="chevron" size={13} className="model-chip-caret" />
      </button>

      {textMenu}

      {open &&
        anchor &&
        createPortal(
          <div
            ref={menuRef}
            className="model-menu"
            style={{
              left: Math.max(8, Math.min(anchor.left, window.innerWidth - MENU_CLAMP_W)),
              bottom: window.innerHeight - anchor.top + 8,
            }}
            onMouseLeave={scheduleHide}
            onScroll={() => {
              // The card is anchored to the row: scrolling the list moves the row.
              if (hoverElRef.current) positionCard(hoverElRef.current);
            }}
          >
            {all.length >= SEARCH_FROM && (
              <div className="model-menu-search">
                <Icon name="search" size={13} />
                <input
                  value={query}
                  placeholder={t('搜索模型…')}
                  onChange={(e) => {
                    setQuery(e.target.value);
                    setActive(0);
                  }}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      pickActive();
                    }
                  }}
                />
              </div>
            )}

            {filtered.map((g) => (
              <Fragment key={g.key}>
                {g.name && <div className="model-menu-group">{g.name}</div>}
                {g.ids.map(renderItem)}
              </Fragment>
            ))}

            {filtered.length === 0 && <div className="model-menu-empty">{t('没有匹配的模型')}</div>}

            <button
              type="button"
              className="model-menu-manage"
              onClick={() => {
                window.dispatchEvent(new CustomEvent('real:open-settings'));
                close();
              }}
            >
              <Icon name="sliders" size={13} />
              <span>{t('管理模型与凭据')}</span>
            </button>

            {pendingKey && (
              <div className="model-key-row">
                <div className="model-key-hint">
                  {t('首次使用 {p}：粘贴一次该厂商的 API Key（{url} 获取，仅存本机后端，之后一键互切）', {
                    p: pendingProvider?.name || prettyModel(pendingKey, modelLabels),
                    url: pendingProvider?.base_url || t('厂商控制台'),
                  })}
                </div>
                <input
                  autoFocus
                  type="password"
                  value={keyInput}
                  placeholder={t('粘贴 API Key')}
                  onChange={(e) => setKeyInput(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.nativeEvent.isComposing || e.keyCode === 229) return;
                    if (e.key === 'Enter' && keyInput.trim()) void doSwitch(pendingKey, keyInput);
                  }}
                />
                <div className="model-key-actions">
                  <button className="btn primary sm" disabled={!keyInput.trim() || switching} onClick={() => void doSwitch(pendingKey, keyInput)}>
                    {t('确认并切换')}
                  </button>
                  <button className="btn sm" onClick={() => setPendingKey(null)} disabled={switching}>
                    {t('取消')}
                  </button>
                </div>
              </div>
            )}
            {err && <div className="model-menu-err">{err}</div>}
          </div>,
          document.body,
        )}

      {open &&
        detailFor &&
        cardPos &&
        createPortal(
          <ModelDetailCard
            cardRef={cardRef}
            modelId={detailFor}
            label={prettyModel(detailFor, modelLabels)}
            provider={detailProvider}
            spec={detailSpec}
            effort={modelEfforts[detailFor] || ''}
            onEnter={cancelHide}
            onLeave={scheduleHide}
            onEffort={(m, v) => void setModelEffort(m, v).catch(() => undefined)}
            peak={peak}
            peakMultiplier={peakMultiplier}
            peakWindows={peakWindowsText(pricingNow?.schedule)}
            needsKey={needsKey(detailFor)}
            style={{ left: cardPos.left, top: cardPos.top }}
          />,
          document.body,
        )}
    </div>
  );
}
