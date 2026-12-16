import { useEffect, useState, type CSSProperties, type RefObject } from 'react';
import { Icon } from '../../../shared/ui/icons';
import { useT } from '../../../shared/i18n';
import type { ModelLabel, ModelPriceInfo, ProviderInfo } from '../../../services/contracts';

/** Effort levels the backend accepts (server/src/routes/settings.rs: low/high/max/none). */
const EFFORT_OPTIONS = ['', 'low', 'high', 'max', 'none'] as const;

interface Props {
  /** Model id (API name) the card describes. */
  modelId: string;
  /** Human-readable version name. */
  label: string;
  /** Owning provider from the archive; null when the model has no provider entry. */
  provider: ProviderInfo | null;
  /** Model spec (ctx / max output / price); null when unknown. */
  spec: ModelLabel | null;
  /** Per-model effort override; empty = follow the global level. */
  effort: string;
  /** Pointer entered / left the card (keeps it alive across the gap to the menu). */
  onEnter: () => void;
  onLeave: () => void;
  onEffort: (model: string, effort: string) => void;
  /** Peak state computed by the caller (schedule mirror lives in shared/lib/pricing). */
  peak: boolean;
  peakMultiplier: number;
  peakWindows: string;
  /** The provider still needs a key before this model can be used. */
  needsKey: boolean;
  /** Card element, so the caller can measure it and keep it inside the viewport. */
  cardRef?: RefObject<HTMLDivElement>;
  style: CSSProperties;
}

function ctxText(ctx?: number): string {
  if (!ctx) return '—';
  if (ctx >= 1_000_000) return `${(ctx / 1_000_000).toFixed(ctx % 1_000_000 === 0 ? 0 : 1)}M`;
  if (ctx >= 1000) return `${Math.round(ctx / 1000)}K`;
  return String(ctx);
}

function money(v: number): string {
  return `¥${v.toFixed(2)}`;
}

function priceValue(p?: ModelPriceInfo): string {
  if (!p) return '—';
  return `${money(p.input_miss)} / ${money(p.output)}`;
}

function protocolText(p: ProviderInfo | null): string {
  if (!p?.protocol) return '';
  return p.protocol === 'responses' ? 'Responses' : 'Chat Completions';
}

export function ModelDetailCard({
  modelId,
  label,
  provider,
  spec,
  effort,
  onEnter,
  onLeave,
  onEffort,
  peak,
  peakMultiplier,
  peakWindows,
  needsKey,
  cardRef,
  style,
}: Props) {
  const t = useT();
  const [sub, setSub] = useState(false);

  // The effort sub-panel is a second view of the same card: a different model resets it.
  useEffect(() => {
    setSub(false);
  }, [modelId]);

  const effortLabel = (v: string): string =>
    v === 'low' ? t('低') : v === 'high' ? t('高') : v === 'max' ? t('最大') : v === 'none' ? t('关') : t('跟随全局');

  const caps: string[] = [];
  if (provider?.vision) caps.push(t('支持看图'));
  if (provider?.web_search) caps.push(t('支持联网搜索'));
  if (provider?.thinking === 'glm_always_on') caps.push(t('思考默认开启'));
  if (provider && !provider.vision) caps.push(t('纯文本'));

  const price = spec?.price;
  const peakApplies = !!price && !price.flat;
  const providerLine = [provider?.name, protocolText(provider)].filter(Boolean).join(' · ');

  return (
    <div
      ref={cardRef}
      className="model-detail"
      style={style}
      onMouseEnter={onEnter}
      onMouseLeave={onLeave}
      role="dialog"
      aria-label={label}
    >
      {sub ? (
        <>
          <button type="button" className="model-sub-back" onClick={() => setSub(false)}>
            <Icon name="chevron" size={12} className="model-sub-back-icon" />
            <span>{t('思考强度')}</span>
          </button>
          {EFFORT_OPTIONS.map((v) => {
            const on = (effort || '') === v;
            return (
              <button
                key={v || 'global'}
                type="button"
                className={`model-sub-opt${on ? ' on' : ''}`}
                onClick={() => {
                  onEffort(modelId, v);
                  setSub(false);
                }}
              >
                <span>{v === '' ? t('跟随全局') : `${effortLabel(v)}（${v}）`}</span>
                {on && <Icon name="check" size={12} />}
              </button>
            );
          })}
          <div className="model-detail-note">{t('这里只改这一个模型。没设过就跟随全局档位；设过之后，该模型每轮按你这档走。')}</div>
        </>
      ) : (
        <>
          <div className="model-detail-name">{label}</div>
          {spec?.desc && <div className="model-detail-desc">{spec.desc}</div>}
          {providerLine && <div className="model-detail-provider">{providerLine}</div>}
          {caps.length > 0 && (
            <div className="model-detail-caps">
              {caps.map((c) => (
                <span key={c} className="model-detail-cap">
                  {c}
                </span>
              ))}
            </div>
          )}

          <div className="model-detail-rows">
            <div className="model-detail-row">
              <span className="model-detail-k">{t('价格')}</span>
              <span className="model-detail-v">
                {priceValue(price)}
                {price?.flat && <span className="model-detail-flag">{t('一口价')}</span>}
              </span>
            </div>
            {price && <div className="model-detail-hint">{t('每百万 token（输入 / 输出）')}</div>}
            <div className="model-detail-row">
              <span className="model-detail-k">{t('上下文窗口')}</span>
              <span className="model-detail-v">{ctxText(spec?.ctx)}</span>
            </div>
            <div className="model-detail-row">
              <span className="model-detail-k">{t('最大输出')}</span>
              <span className="model-detail-v">{ctxText(spec?.max_output)}</span>
            </div>
            <button type="button" className="model-detail-link" onClick={() => setSub(true)}>
              <span className="model-detail-k">{t('思考强度')}</span>
              <span className="model-detail-v">{effortLabel(effort || '')}</span>
              <Icon name="chevron" size={12} className="model-detail-arrow" />
            </button>
            <div className="model-detail-row">
              <span className="model-detail-k">{t('峰谷价')}</span>
              <span className="model-detail-v">
                {peakApplies ? (peak ? t('高峰价 ×{n}', { n: peakMultiplier }) : t('平峰价')) : t('一口价')}
              </span>
            </div>
            {peakApplies && peakWindows && (
              <div className="model-detail-hint">{t('高峰时段 {w}', { w: peakWindows })}</div>
            )}
          </div>

          {needsKey && (
            <div className="model-detail-warn">
              <Icon name="alert" size={13} />
              <span>{t('这个厂商还没有 API Key —— 点模型名会先让你粘贴一次')}</span>
            </div>
          )}
          <div className="model-detail-note">{t('这里只改这一个模型。没设过就跟随全局档位；设过之后，该模型每轮按你这档走。')}</div>
        </>
      )}
    </div>
  );
}
