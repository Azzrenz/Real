import { useEffect, useRef, useState } from 'react';




import { SkillPicker, preloadSkills } from './SkillPicker';

import { Icon } from '../../../shared/ui/icons';

import { useT } from '../../../shared/i18n';

import { ModelPicker } from '../../settings/components/ModelPicker';

import { useToastStore } from '../../../shared/store/toastStore';
import { useLightbox } from '../../../shared/store/lightboxStore';

import { useSettings } from '../../settings/store/settingsStore';

import { MAX_ATTACHMENTS, mergeAttachments, type Attachment } from '../lib/attachments';

import { useIsMobile } from '../../../shared/lib/viewport';
import { voiceEngine, type VoiceState } from './voice';
import { speak } from './speak';
import { classifyIntent } from './intent';

import './composer.css';

function fmtSize(n: number): string {

  if (!n) return '';

  if (n < 1024) return `${n} B`;

  if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`;

  return `${(n / 1024 / 1024).toFixed(1)} MB`;

}

/** Textarea max height - also the overflow line for pasted text: a paste that needs more room

 *  than this becomes a .txt attachment instead of filling the box.

 *  Fixed rather than a share of the window, so the drag ceiling and this line always agree. */

const INPUT_H_MAX = 480;

/** Textarea baseline height, doubling as the drag lower bound — the two must match,

 *  otherwise the box jumps on the first drag. Paired with `.chat-input-box textarea { height }`

 *  in composer.css: change one, change the other.

 */

const INPUT_H_BASE = 84;

/** 手机版的基线高度：84px 是给桌面三行输入留的，390px 屏上它吃掉太多竖向空间。

 *  只改手机这一路，桌面仍走 INPUT_H_BASE。 */

const INPUT_H_BASE_MOBILE = 48;

/** Auto-grow ceiling: the box follows the text up to here, then scrolls. Kept well below

 *  INPUT_H_MAX (the paste-to-attachment line) and mirrored by `.chat-input-box textarea

 *  { max-height }` in composer.css: change one, change the other.

 */

const INPUT_H_GROW_MAX = 164;

/** Fallback for overflowsInput() when the textarea is not mounted and cannot be measured. */

const PASTE_AS_FILE_CHARS = 1000;

/** Would this text need more room than the box can ever show?

 *  Measured on an offscreen probe that copies the live textarea's metrics, so it is a real

 *  wrap calculation rather than a character-count guess. Only ever asked about text arriving

 *  through a paste event: whatever the user types or dictates stays in the box no matter how

 *  long it gets - telling those two sources apart is the whole point. */

function overflowsInput(text: string): boolean {

  const ta = document.querySelector<HTMLTextAreaElement>('.chat-input-box textarea');

  if (!ta) return text.length > PASTE_AS_FILE_CHARS;

  const cs = getComputedStyle(ta);

  const probe = document.createElement('textarea');

  probe.style.position = 'absolute';

  probe.style.left = '-9999px';

  probe.style.visibility = 'hidden';

  probe.style.width = `${ta.clientWidth}px`;

  probe.style.font = cs.font;

  probe.style.lineHeight = cs.lineHeight;

  probe.style.letterSpacing = cs.letterSpacing;

  probe.style.padding = cs.padding;

  probe.style.border = 'none';

  probe.style.boxSizing = cs.boxSizing;

  probe.style.whiteSpace = 'pre-wrap';

  probe.style.wordBreak = 'break-word';

  probe.value = text;

  document.body.appendChild(probe);

  const h = probe.scrollHeight;

  probe.remove();

  return h > INPUT_H_MAX;

}

interface Props {

  value: string;

  onChange: (v: string) => void;

  attachments: Attachment[];

  onAttachmentsChange: (list: Attachment[]) => void;

  onSend: () => void;

  onCancel: () => void;

  onKeyDown: (e: React.KeyboardEvent<HTMLTextAreaElement>) => void;

  inputRef: React.Ref<HTMLTextAreaElement>;

  busy: boolean;

  sending: boolean;

  showJumpDown: boolean;

  onJumpToBottom: () => void;

  onManageSkills: () => void;

  pickedSkill: string[];

  onPickSkill: (name: string) => void;

  onRemoveSkill: (name: string) => void;

  /** 口令语音（「星星月亮 + 内容」）识别成功后直接发送这段文字；不传则退化为填输入框。 */
  onVoiceSend?: (text: string) => void;

  /** Idle label on the send button: the start page calls it "开始", a task calls it "发送". */

  sendLabelIdle?: string;

}

export function Composer({

  value,

  onChange,

  attachments,

  onAttachmentsChange,

  onSend,

  onCancel,

  onKeyDown,

  inputRef,

  busy,

  sending,

  showJumpDown,

  onJumpToBottom,

  onManageSkills,

  pickedSkill,

  onPickSkill,

  onRemoveSkill,
  onVoiceSend,

  sendLabelIdle,

}: Props) {

  const t = useT();

  const isMobile = useIsMobile();

  const baseH = isMobile ? INPUT_H_BASE_MOBILE : INPUT_H_BASE;

  const [dragOver, setDragOver] = useState(false);

  const [skillsOpen, setSkillsOpen] = useState(false);

  const [skillRect, setSkillRect] = useState<DOMRect | null>(null);

  const skillBtnRef = useRef<HTMLButtonElement>(null);

  const showToast = useToastStore((s) => s.show);
  // ── 语音输入：话筒按钮 + Ctrl+D 开关；说「星星月亮 …」直接发送、不带口令只填输入框 ──
  const [voiceState, setVoiceState] = useState<VoiceState>(() => voiceEngine.getState());
  const [wakeMode, setWakeMode] = useState(() => voiceEngine.isWakeMode());
  const voiceRefs = useRef({ value, onChange, onVoiceSend, t });
  voiceRefs.current = { value, onChange, onVoiceSend, t };
  // 开始聆听那一刻输入框里的底稿：实时预览/定稿都在它下面追加；失败或取消原样恢复
  const voiceBaseRef = useRef<string | null>(null);
  // 语音唤醒确认态：喊「星星月亮 + 内容」先暂存，说「确认/发送」才真正发送
  const pendingVoiceRef = useRef<string | null>(null);
  // 单独喊了「星星月亮」后 10 秒内，下一句不带唤醒词的话当指令
  const awakeUntilRef = useRef(0);
  useEffect(() => {
    setVoiceState(voiceEngine.getState());
    // 口令前缀：星星月亮（同音字兜底：兴兴/醒醒、悦亮/越亮…）；连喊几声也认
    const splitWake = (text: string) => {
      const m = text.match(/^(?:(?:[星兴醒][星兴醒][\s,，。.!！、:：]*[月悦越阅亮][月悦越阅亮])[\s,，。.!！、:：]*)+/);
      if (!m) return { rest: text, wake: false };
      return { rest: text.slice(m[0].length).trim(), wake: true };
    };
    const joinVoice = (base: string, text: string) =>
      base ? (/[A-Za-z0-9]$/.test(base) ? `${base} ${text}` : `${base}${text}`) : text;
    voiceEngine.bind({
      onState: (s) => {
        if (s === 'listening') {
          voiceBaseRef.current = voiceRefs.current.value;
        } else if (s === 'off' && voiceBaseRef.current !== null) {
          // 没有定稿（出错/取消）就还原原始输入，实时预览的残句不留在输入框里
          const base = voiceBaseRef.current;
          voiceBaseRef.current = null;
          if (voiceRefs.current.value !== base) voiceRefs.current.onChange(base);
        }
        setVoiceState(s);
      },
      // 边说边显示：整段前缀的当前识别结果直接写进输入框（带口令时只显示口令后的内容）
      onPartial: (raw) => {
        if (voiceBaseRef.current === null) return;
        const text = raw.trim();
        if (!text) return;
        const { rest, wake } = splitWake(text);
        const shown = wake ? rest : text;
        const base = voiceBaseRef.current;
        voiceRefs.current.onChange(shown ? joinVoice(base, shown) : base);
      },
      onTranscript: (raw) => {
        const text = raw.trim();
        if (!text) return;
        const base = voiceBaseRef.current ?? voiceRefs.current.value;
        voiceBaseRef.current = null; // 已定稿：off 时不再回滚
        const { onChange: change, onVoiceSend: sendVoice, t: tr } = voiceRefs.current;
        const { rest, wake } = splitWake(text);
        if (wake) {
          if (!rest) {
            change(base);
            useToastStore.getState().show(tr('我在，说吧：「星星月亮 + 要做的事」'), 'info');
            return;
          }
          if (sendVoice) {
            sendVoice(rest);
            return;
          }
          change(joinVoice(base, rest));
          return;
        }
        // 不带口令只填入输入框，不擅自发送
        change(joinVoice(base, text));
        window.requestAnimationFrame(() =>
          document.querySelector<HTMLTextAreaElement>('.chat-input-box textarea')?.focus(),
        );
      },
      onWakeModeChange: (on) => setWakeMode(on),
      onWakeTranscript: (rawText) => {
        void (async () => {
        console.log('[voice] wake transcript:', rawText);
        const text = rawText.trim().replace(/[。.!！,，]+$/, '');
        if (!text) return;
        const { rest, wake } = splitWake(text);

        if (pendingVoiceRef.current !== null) {
          const intent = await classifyIntent(text);
          if (intent === 'cancel') {
            pendingVoiceRef.current = null;
            voiceRefs.current.onChange('');
            const msg = t('已取消，没发出去');
            useToastStore.getState().show(msg, 'info');
            speak(msg);
            return;
          }
          if (intent === 'confirm') {
            const finalText = pendingVoiceRef.current;
            pendingVoiceRef.current = null;
            const sendVoice = voiceRefs.current.onVoiceSend;
            if (sendVoice) sendVoice(finalText);
            awakeUntilRef.current = Date.now() + 10000;
            return;
          }
          const add = wake ? rest : text;
          if (!add) return;
          pendingVoiceRef.current += add;
          // 暂存内容实时写进输入框，用户能看到自己说了什么；静默追加，不重复播报同一句
          voiceRefs.current.onChange(pendingVoiceRef.current);
          return;
        }
        // 已唤醒：下一句不带唤醒词的话当指令
        if (!wake && Date.now() < awakeUntilRef.current) {
          awakeUntilRef.current = 0;
          pendingVoiceRef.current = text;
          voiceRefs.current.onChange(text);
          const msg = t('好的，说「确认发送」我就发出去，也可以继续补充');
          useToastStore.getState().show(msg, 'info');
          speak(msg);
          return;
        }
        if (!wake) return;
        if (!rest) {
          awakeUntilRef.current = Date.now() + 10000;
          const msg = t('我在，说吧');
          useToastStore.getState().show(msg, 'info');
          speak(msg);
          return;
        }
        awakeUntilRef.current = 0;
        pendingVoiceRef.current = rest;
        voiceRefs.current.onChange(rest);
        const msg = t('好的，说「确认发送」我就发出去，也可以继续补充');
        useToastStore.getState().show(msg, 'info');
        speak(msg);
        })();
      },
      onError: (msg) => useToastStore.getState().show(msg, 'error'),
    });
    // 页面加载即进入唤醒监听：喊一声就用，不必先点开关
    void voiceEngine.startWake();
    return () => {
      // 唤醒是全局常驻，不随组件卸载关闭；只解绑回调，避免严格模式两次挂载把麦克风关掉
      voiceEngine.bind(null);
    };
    // 只绑一次：运行时值全走 voiceRefs，避免每次输入重绑 + 打断录音
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const autoApprove = useSettings((s) => s.autoApproveDanger);

  const toggleAutoApprove = useSettings((s) => s.toggleAutoApproveDanger);

  const agentMode = useSettings((s) => s.agentMode);

  const setAgentMode = useSettings((s) => s.setAgentMode);

  const fileRef = useRef<HTMLInputElement>(null);

  const addFiles = async (files: File[]) => {

    if (files.length === 0) return;

    const { list, rejected } = await mergeAttachments(attachments, files);

    // 行内标记：附件进来时在光标处插一个 [图片1] / [附件1]，模型能按编号对上图和那句话。
    const used = new Set(
      attachments.map((a) => Number((a.label ?? '').match(/\d+/)?.[0] ?? 0)).filter(Boolean),
    );
    let nextNo = Math.max(0, ...used) + 1;
    const labels: string[] = [];
    const marked = list.map((a, i) => {
      if (i < attachments.length) return a;
      const mark = a.kind === 'image' ? `[图片${nextNo}]` : `[附件${nextNo}]`;
      nextNo += 1;
      labels.push(mark);
      return { ...a, label: mark };
    });
    if (labels.length > 0) {
      const ta = inputRef && 'current' in inputRef ? inputRef.current : null;
      const start = ta?.selectionStart ?? value.length;
      const end = ta?.selectionEnd ?? value.length;
      const before = value.slice(0, start);
      const after = value.slice(end);
      const leftSpace = before && !/\s$/.test(before) ? ' ' : '';
      const rightSpace = after && !/^\s/.test(after) ? ' ' : '';
      const next = `${before}${leftSpace}${labels.join(' ')}${rightSpace}${after}`;
      onChange(next);
      window.requestAnimationFrame(() => {
        ta?.focus();
        const caret = (before + leftSpace + labels.join(' ')).length;
        ta?.setSelectionRange(caret, caret);
      });
    }
    onAttachmentsChange(marked);

    for (const r of rejected) showToast(r, 'error');

  };

  const canSend = (!!value.trim() || attachments.length > 0) && !busy && !sending;

  const interjectReady = busy && !!value.trim();

  const doSend = () => {

    if (interjectReady) {

      onSend();

      return;

    }

    if (!canSend) return;

    onSend();

  };

  const [resizeH, setResizeH] = useState<number | null>(null);

  // Follow the text up to the ceiling, then scroll. A manual drag (resizeH) owns the height

  // once used, so auto-grow steps aside rather than fighting it.

  useEffect(() => {

    const ta = document.querySelector<HTMLTextAreaElement>('.chat-input-box textarea');

    if (!ta || resizeH) return;

    ta.style.height = 'auto';

    ta.style.height = `${Math.min(Math.max(ta.scrollHeight, baseH), INPUT_H_GROW_MAX)}px`;

  }, [value, resizeH, baseH]);

  const startResize = (e: React.MouseEvent) => {

    // 触屏上没有 mousemove，拖拽调高拿不到第二个事件 —— 手机上直接不做这件事

    // （拖拽条本身也已被 mobile.css 隐藏）。

    if (isMobile) return;

    e.preventDefault();

    const startY = e.clientY;

    const ta = (e.currentTarget.closest('.chat-input-box')?.querySelector('textarea') as HTMLTextAreaElement | null);

    const startH = ta?.getBoundingClientRect().height ?? INPUT_H_BASE;

    const onMove = (ev: MouseEvent) => {

      const delta = startY - ev.clientY;

      setResizeH(Math.min(INPUT_H_MAX, Math.max(INPUT_H_BASE, startH + delta)));

    };

    const onUp = () => {

      window.removeEventListener('mousemove', onMove);

      window.removeEventListener('mouseup', onUp);

      document.body.classList.remove('is-resizing-h');

    };

    window.addEventListener('mousemove', onMove);

    window.addEventListener('mouseup', onUp);

    document.body.classList.add('is-resizing-h');

  };

  return (

    <div

      className={`chat-input-wrap${dragOver ? ' drag-over' : ''}`}

      onDragOver={(e) => {

        e.preventDefault();

        setDragOver(true);

      }}

      onDragLeave={(e) => {

        if (e.currentTarget.contains(e.relatedTarget as Node)) return;

        setDragOver(false);

      }}

      onDrop={(e) => {

        e.preventDefault();

        setDragOver(false);

        void addFiles([...e.dataTransfer.files]);

      }}

    >

      {showJumpDown && (

        <button

          type="button"

          className="jump-down"

          onMouseDown={(e) => e.preventDefault()}

          onClick={onJumpToBottom}

          aria-label={t('一键到底')}

        >

          <Icon name="chevron-down" size={20} strokeWidth={2} />

        </button>

      )}

      <div className="input-drag-handle" onMouseDown={startResize} title={t('拖动调整输入区高度')}>

        <span className="input-drag-grip" aria-hidden />

      </div>

      <div className="chat-input-box">

        {dragOver && (

          <div className="attach-drop-hint">

            <Icon name="doc" size={16} />

            {t('松手即添加附件（最多 {n} 个）', { n: MAX_ATTACHMENTS })}

          </div>

        )}

        {pickedSkill.length > 0 && (

          <div className="compose-skill-row">

            {pickedSkill.map((n) => (

              <span key={n} className="compose-skill-chip" title={t('已挂技能：{name}', { name: n })}>

                <Icon name="water" size={12} className="compose-skill-icon" />

                <span className="compose-skill-name">{n}</span>

                <button

                  type="button"

                  className="compose-skill-x"

                  onClick={() => onRemoveSkill(n)}

                  title={t('移除技能')}

                  aria-label={t('移除技能 {name}', { name: n })}

                >

                  <Icon name="x" size={11} />

                </button>

              </span>

            ))}

            <span className="compose-skill-hint">

              {pickedSkill.length > 1

                ? t('已常驻 {n} 个技能：以后每轮自动带上', { n: pickedSkill.length })

                : t('已常驻：以后每轮自动带上')}

            </span>

          </div>

        )}

        {attachments.length > 0 && (

          <div className="attach-row">

            {attachments.map((a) => (

              <span className={`attach-chip${a.kind === 'image' ? ' attach-chip--image' : ''}`} key={a.id}>

                {a.kind === 'image' ? (

                  <img
                    className="attach-img"
                    src={a.dataUrl}
                    alt={a.name}
                    role="button"
                    tabIndex={0}
                    title={t('点击预览')}
                    onClick={() => {
                      const imgs = attachments.filter((x) => x.kind === 'image');
                      const at = Math.max(0, imgs.findIndex((x) => x.id === a.id));
                      useLightbox.getState().open(
                        imgs.map((x) => ({ url: x.dataUrl, name: x.name })),
                        at,
                      );
                    }}
                    onKeyDown={(e) => {
                      if (e.key !== 'Enter' && e.key !== ' ') return;
                      e.preventDefault();
                      const imgs = attachments.filter((x) => x.kind === 'image');
                      const at = Math.max(0, imgs.findIndex((x) => x.id === a.id));
                      useLightbox.getState().open(
                        imgs.map((x) => ({ url: x.dataUrl, name: x.name })),
                        at,
                      );
                    }}
                  />

                ) : (

                  <span className="attach-file-icon">

                    <Icon name="doc" size={18} />

                  </span>

                )}

                <span className="attach-meta">

                  <span className="attach-name" title={a.name}>{a.name}</span>

                  <span className="attach-size">{fmtSize(a.size)}</span>

                </span>

                <button

                  className="attach-remove"

                  onClick={() => onAttachmentsChange(attachments.filter((x) => x.id !== a.id))}

                  title={t('移除附件')}

                  aria-label={t('移除附件 {name}', { name: a.name })}

                >

                  <Icon name="x" size={12} />

                </button>

              </span>

            ))}

          </div>

        )}

        <textarea

          ref={inputRef}

          value={value}

          placeholder={

            busy

              ? (isMobile

                  ? t('打字后按 Enter 插话')

                  : t('任务运行中——输入文字按 Enter 插话（入队，下一轮自动生效）'))

              : (isMobile

                  ? t('描述任务，或随便聊聊…')

                  : t('描述任务或随便聊聊…（可拖入/粘贴文件作为附件）'))

          }

          onChange={(e) => onChange(e.target.value)}

          onKeyDown={onKeyDown}

          onPaste={(e) => {

            const files = [...e.clipboardData.files];

            if (files.length > 0) {

              e.preventDefault();

              void addFiles(files);

              return;

            }

            const text = e.clipboardData.getData('text/plain');

            // 粘贴**矢量图**：SVG 在剪贴板里是**文本**（`clipboardData.files` 为空），

            // 旧逻辑只会在它超长时包成 `.txt` —— 用户拿到的是一坨文字而不是插图，

            // 看上去就是"只能发文字、发不了附件"。识别成 SVG 就还它 `.svg` 的身份：

            // 后端按**文本 XML** 注入（见 chat.rs 的 svg 分支），模型直接读得懂图形。

            const svgSrc = text.trimStart().replace(/^<\?xml[^>]*\?>/i, '').trimStart();

            if (/^<svg[\s>]/i.test(svgSrc)) {

              e.preventDefault();

              void addFiles([

                new File([text], t('粘贴矢量图_{n}.svg', { n: text.length }), { type: 'image/svg+xml' }),

              ]);

              return;

            }

            if (text && overflowsInput(text)) {

              e.preventDefault();

              void addFiles([new File([text], t('粘贴文本_{n}字.txt', { n: text.length }), { type: 'text/plain' })]);

            }

          }}

          style={resizeH ? { height: resizeH, maxHeight: resizeH } : undefined}

        />

        <div className="chat-input-foot">

          <div className="chat-input-foot-left">

            <ModelPicker />

            <button

              type="button"

              className="btn ghost sm"

              onClick={() => fileRef.current?.click()}

              title={t('添加附件：图片 / 文档（也可直接拖入、粘贴，或按 Ctrl+Shift+A 截屏）')}

              aria-label={t('添加附件')}

            >

              <Icon name="doc" size={14} />

            </button>

            <input

              ref={fileRef}

              type="file"

              multiple

              style={{ display: 'none' }}

              onChange={(e) => {

                // `files` 是活集合，先拷出来再清空 value —— 否则同名文件第二次选不上

                const picked = [...(e.target.files ?? [])];

                e.target.value = '';

                void addFiles(picked);

              }}

            />

            <button

              ref={skillBtnRef}

              data-skill-toggle

              className={`btn ghost sm${skillsOpen ? ' is-active' : ''}`}

              onClick={() => {

                if (skillsOpen) {

                  setSkillsOpen(false);

                  return;

                }

                const r = skillBtnRef.current?.getBoundingClientRect();

                if (r) setSkillRect(r);

                setSkillsOpen(true);

              }}

              onMouseEnter={preloadSkills}

              title={t('技能：点一条直接调用')}

              aria-label={t('技能列表')}

              aria-haspopup="menu"

              aria-expanded={skillsOpen}

            >

              {t('技能')}

            </button>

            <div className="mode-switch" role="group" aria-label={t('Agent 自主档')}>

              {([
                ['strict', t('稳妥')],
                ['tools', t('工具全开')],
                ['freehand', t('全自主')],
              ] as const).map(([mode, label]) => (

                <button

                  key={mode}

                  type="button"

                  className={agentMode === mode ? 'on' : ''}

                  onClick={() => void setAgentMode(mode)}

                  aria-pressed={agentMode === mode}

                  title={mode === 'strict'

                    ? t('稳妥：完整工具面，危险操作逐次确认')

                    : mode === 'tools'

                      ? t('工具全开：所有工具可用，危险操作自动放行')

                      : t('全自主：只给 run 命令，模型自己决定步骤；realGuard 在改 Real 自身时提醒')}

                >

                  {label}

                </button>

              ))}

            </div>

            <button

              type="button"

              className={`danger-toggle${autoApprove ? ' on' : ''}`}

              onClick={toggleAutoApprove}

              aria-pressed={autoApprove}

              title={

                autoApprove

                  ? t('危险操作自动放行中：删除/注册表/敏感写入不再弹窗，直接批准。点此恢复逐次确认')

                  : t('危险操作逐次确认中：每次删除/注册表/敏感写入都会弹窗问你。点此改为自动放行')

              }

            >

              <span className="danger-toggle-dot" aria-hidden />

              {autoApprove ? t('自动放行') : t('确认弹窗')}

            </button>

          </div>

          <div className="chat-input-foot-right">

            <button
              type="button"
              className={`wake-toggle${wakeMode ? ' on' : ''}`}
              onClick={() => void (wakeMode ? voiceEngine.stopWake() : voiceEngine.startWake())}
              aria-pressed={wakeMode}
              title={t(wakeMode
                ? '待命中：后台监听唤醒词「星星月亮」，喊了才唤醒。点此关闭'
                : '开启语音唤醒：麦克风常驻监听，喊「星星月亮」即可唤醒并说话（音频不出本机）')}
            >
              <span className="wake-toggle-dot" aria-hidden />
              {wakeMode ? t('待命中') : t('语音唤醒')}
            </button>

            <button
              type="button"
              className={`voice-btn voice-btn--${voiceState}`}
              onClick={() => void voiceEngine.toggle()}
              disabled={voiceState === 'processing'}
              aria-pressed={voiceState !== 'off'}
              title={
                voiceState === 'off'
                  ? t('语音输入（Ctrl+D）：说「星星月亮 + 要做的事」直接发送，不带口令只填入输入框')
                  : voiceState === 'listening'
                    ? t('正在聆听… 点一下或 Ctrl+D 停止并识别')
                    : t('正在识别这句话…')
              }
              aria-label={voiceState === 'off' ? t('语音输入') : t('停止语音')}
            >
              {voiceState === 'listening' ? (
                <span className="voice-orb" aria-hidden="true">
                  <i /><i /><i /><i /><i />
                </span>
              ) : (
                <Icon
                  name={voiceState === 'processing' ? 'spinner' : 'mic'}
                  size={14}
                  className={voiceState === 'processing' ? 'icon-spin' : undefined}
                />
              )}
              {voiceState !== 'listening' && (
                <span>{voiceState === 'processing' ? t('识别中…') : t('语音')}</span>
              )}
            </button>

            <button

              className={`composer-send${busy ? (interjectReady ? ' interject' : ' running') : sending ? ' sending' : ''}`}

              onClick={busy ? (interjectReady ? doSend : onCancel) : doSend}

              disabled={!busy && !canSend}

              title={busy ? (interjectReady ? t('发送插话（入队，下一轮生效）') : t('停止当前任务')) : (sendLabelIdle || t('发送'))}

              aria-label={busy ? (interjectReady ? t('发送插话') : t('停止')) : (sendLabelIdle || t('发送'))}

            >

              {busy ? (

                interjectReady ? (

                  <Icon name="send" size={13} />

                ) : (

                  <Icon name="stop" size={13} strokeWidth={2.2} />

                )

              ) : sending ? (

                <Icon name="spinner" size={13} className="icon-spin" />

              ) : (

                <Icon name="send" size={13} />

              )}

              {busy ? (interjectReady ? t('发送插话') : t('停止')) : sending ? t('发送中') : (sendLabelIdle || t('发送'))}

            </button>

          </div>

        </div>

      </div>

      {skillsOpen && skillRect && (

        <SkillPicker

          anchorRect={skillRect}

          onPick={(n) => {

            onPickSkill(n);

            setSkillsOpen(false);

            document.querySelector<HTMLTextAreaElement>('.chat-input-box textarea')?.focus();

          }}

          onManage={onManageSkills}

          onClose={() => setSkillsOpen(false)}

        />

      )}

    </div>

  );

}
