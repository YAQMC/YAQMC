import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { copyTextToClipboard } from '../application/song-sharing';
import { getHostBridge } from '../application/yaqmc-runtime';
import type { LyricDocument, Song } from '../domain/music';

export function LyricExcerptDialog({
  lyrics,
  song,
  initial,
  onClose,
}: {
  lyrics: LyricDocument;
  song: Song;
  initial: number;
  onClose: () => void;
}) {
  const { t } = useTranslation('details');
  const { t: common } = useTranslation('common');
  const ref = useRef<HTMLDialogElement>(null);
  const [selected, setSelected] = useState(new Set([initial]));
  const [options, setOptions] = useState({
    translation: false,
    romanization: false,
    credits: false,
  });
  const [status, setStatus] = useState<'copied' | 'failed' | null>(null);
  useEffect(() => {
    const dialog = ref.current;
    if (dialog?.showModal) dialog.showModal();
    else dialog?.setAttribute('open', '');
    dialog
      ?.querySelector<HTMLInputElement>('[data-line]:checked')
      ?.scrollIntoView?.({ block: 'nearest' });
    return () => dialog?.close?.();
  }, []);
  const copy = async () => {
    const lines = lyrics.lines.flatMap((line, index) =>
      selected.has(index)
        ? [
            line.text,
            options.translation && line.translation,
            options.romanization && line.romanization,
          ].filter(Boolean)
        : [],
    );
    if (options.credits)
      lines.push(`— ${song.title} · ${song.artists.map((artist) => artist.name).join(', ')}`);
    try {
      await copyTextToClipboard(lines.join('\n'), getHostBridge().clipboard?.writeText);
      setStatus('copied');
    } catch {
      setStatus('failed');
    }
  };
  return (
    <dialog ref={ref} className="lyric-excerpt" aria-label={t('copy')} onCancel={onClose}>
      <h2>{t('copy')}</h2>
      <div className="lyric-excerpt__options">
        {(['translation', 'romanization', 'credits'] as const)
          .filter((key) => key === 'credits' || lyrics.lines.some((line) => line[key]))
          .map((key) => (
            <label key={key}>
              <input
                type="checkbox"
                checked={options[key]}
                onChange={(event) => {
                  setStatus(null);
                  setOptions({ ...options, [key]: event.target.checked });
                }}
              />{' '}
              {t(key)}
            </label>
          ))}
      </div>
      <div className="lyric-excerpt__lines">
        {lyrics.lines.map((line, index) => (
          <label key={line.id}>
            <input
              type="checkbox"
              data-line
              checked={selected.has(index)}
              onChange={(event) => {
                const next = new Set(selected);
                if (event.target.checked) next.add(index);
                else next.delete(index);
                setSelected(next);
                setStatus(null);
              }}
            />
            <span lang={lyrics.metadata.language}>
              {line.text}
              {options.translation && line.translation && (
                <small lang={lyrics.metadata.translatedLanguage}>{line.translation}</small>
              )}
              {options.romanization && line.romanization && <small>{line.romanization}</small>}
            </span>
          </label>
        ))}
      </div>
      <footer>
        <span role="status">{status && t(status)}</span>
        <button className="button button--secondary" onClick={onClose}>
          {common('close')}
        </button>
        <button className="button" disabled={!selected.size} onClick={() => void copy()}>
          {t('copy')}
        </button>
      </footer>
    </dialog>
  );
}
