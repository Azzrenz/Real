
import { useEffect, useState } from 'react';
import { Icon } from '../../../shared/ui/icons';
import { skillsApi } from '../../../services/domains/skills';
import { useLightbox } from '../../../shared/store/lightboxStore';
import type { Attachment } from '../lib/attachments';

let skillNamesPromise: Promise<Set<string>> | null = null;
function loadSkillNames(): Promise<Set<string>> {
  if (!skillNamesPromise) {
    skillNamesPromise = skillsApi
      .list()
      .then((r) => new Set(r.skills.map((s) => s.name)))
      .catch(() => new Set<string>());
  }
  return skillNamesPromise;
}

export function UserBubbleText({ text, attachments = [] }: { text: string; attachments?: Attachment[] }) {
  const [known, setKnown] = useState<Set<string> | null>(null);
  useEffect(() => {
    void loadSkillNames().then(setKnown);
  }, []);

  /** 把 [图片1] 这类标记替换成可点开的缩略图，位置就在用户那句话里。 */
  const renderText = (src: string) =>
    src.split(/(\[(?:图片|附件)\d+\])/g).map((part, i) => {
      const hit = attachments.find((a) => a.label === part);
      if (!hit || !hit.dataUrl || hit.kind !== 'image') return <span key={i}>{part}</span>;
      const imgs = attachments.filter((a) => a.kind === 'image' && a.dataUrl);
      const at = Math.max(0, imgs.findIndex((a) => a.id === hit.id));
      return (
        <button
          key={`${hit.id}-${i}`}
          type="button"
          className="bubble-inline-att"
          title={`${hit.label} · ${hit.name}（点击查看大图）`}
          onClick={() => useLightbox.getState().open(
            imgs.map((a) => ({ url: a.dataUrl, name: a.name })), at,
          )}
        >
          <img src={hit.dataUrl} alt={hit.name} />
        </button>
      );
    });

  if (known) {
    const m = text.match(/^(?:\/[^\s/]+(?:\s|$))+/);
    if (m) {
      const names = m[0].trim().split(/\s+/).map((s) => s.replace(/^\//, ''));
      if (names.length > 0 && names.every((n) => known.has(n))) {
        const rest = text.slice(m[0].length);
        return (
          <>
            <span className="bubble-skill-row">
              {names.map((n) => (
                <span key={n} className="compose-skill-chip bubble-skill-chip">
                  <Icon name="flame" size={11} className="compose-skill-icon" />
                  <span className="compose-skill-name">{n}</span>
                </span>
              ))}
            </span>
            {rest && <span className="bubble-rest">{renderText(rest)}</span>}
          </>
        );
      }
    }
  }
  return <>{renderText(text)}</>;
}
