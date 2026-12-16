import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { LyricPlayer } from '@applemusic-like-lyrics/react';
import type { LyricLine as AmllLyricLine, LyricLineMouseEvent } from '@applemusic-like-lyrics/core';
import { AlignLeft, Music2 } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import {
  buildLyricsRenderModel,
  type RenderLyricLine,
} from '../../application/lyrics-render-model';
import type {
  AmllSettings,
  LyricWordEffect,
  SecondaryLyricVisibility,
} from '../../application/preferences';
import { usePlayerStore } from '../../application/player-store';
import { useLyricTextScript } from '../../application/use-lyric-text-script';
import { presentLyricLine } from '../../application/lyrics-text';
import {
  installWordAnimation,
  type LyricWordAnimation,
} from '../../application/lyrics-word-animation';
import type { LyricDocument } from '../../domain/music';

import '@applemusic-like-lyrics/core/style.css';

function toAmllLyricLine(line: RenderLyricLine): AmllLyricLine {
  return {
    words: line.words.map((word) => ({
      startTime: word.startTimeMs,
      endTime: word.endTimeMs,
      word: word.text,
    })),
    translatedLyric: line.translatedLyric,
    romanLyric: line.romanLyric,
    startTime: line.startTimeMs,
    endTime: line.endTimeMs,
    isBG: line.isBackground,
    isDuet: line.isDuet,
  };
}

function lyricTimeMs(
  getPositionMs: () => number,
  presentationOffsetMs: number,
  document: LyricDocument,
): number {
  return Math.max(
    0,
    Math.round(getPositionMs() + presentationOffsetMs - document.metadata.offsetMs),
  );
}

/** AMLL expects frequent time updates; keep this clock independent from lyric-boundary renders. */
function useAmllCurrentTime(
  document: LyricDocument | null,
  getPositionMs: () => number,
  presentationOffsetMs: number,
  timelineRevision: number,
  isPlaying: boolean,
): number {
  const current = useCallback(
    () => (document ? lyricTimeMs(getPositionMs, presentationOffsetMs, document) : 0),
    [document, getPositionMs, presentationOffsetMs],
  );
  const [currentTime, setCurrentTime] = useState(current);

  useEffect(() => {
    let frame: number | null = null;
    const update = () => setCurrentTime(current());
    const tick = () => {
      update();
      frame = window.requestAnimationFrame(tick);
    };

    update();
    if (isPlaying) frame = window.requestAnimationFrame(tick);
    return () => {
      if (frame !== null) window.cancelAnimationFrame(frame);
    };
  }, [current, isPlaying, timelineRevision]);

  return currentTime;
}

function useReducedMotion(): boolean {
  const [reducedMotion, setReducedMotion] = useState(
    () =>
      typeof window.matchMedia === 'function' &&
      window.matchMedia('(prefers-reduced-motion: reduce)').matches,
  );

  useEffect(() => {
    if (typeof window.matchMedia !== 'function') return;
    const media = window.matchMedia('(prefers-reduced-motion: reduce)');
    const update = () => setReducedMotion(media.matches);
    update();
    media.addEventListener('change', update);
    return () => media.removeEventListener('change', update);
  }, []);

  return reducedMotion;
}

function LyricsMessage({
  icon = 'lyrics',
  title,
  detail,
}: {
  icon?: 'lyrics' | 'instrumental';
  title: string;
  detail: string;
}) {
  return (
    <div className="lyrics-stage__message">
      {icon === 'instrumental' ? <Music2 size={25} /> : <AlignLeft size={25} />}
      <strong>{title}</strong>
      <span>{detail}</span>
    </div>
  );
}

function StaticLyrics({
  document,
  selectLyricLine,
  align,
  allowSeek,
  seek,
  presentationOffsetMs,
}: {
  document: LyricDocument;
  selectLyricLine?: (index: number) => void;
  align: 'left' | 'center' | 'right';
  allowSeek: boolean;
  seek: (positionMs: number) => void;
  presentationOffsetMs: number;
}) {
  const chineseScript = useLyricTextScript();
  const lines = useMemo(
    () => document.lines.map((line) => presentLyricLine(line, chineseScript)),
    [chineseScript, document],
  );
  return (
    <div
      lang={document.metadata.language}
      className="lyrics-stage__amll-static"
      data-align={align}
      style={{ textAlign: align }}
    >
      {lines.map((line, index) => (
        <button
          key={line.id}
          type="button"
          className="lyrics-stage__static-line"
          aria-label={line.text}
          onContextMenu={
            selectLyricLine
              ? (event) => {
                  event.preventDefault();
                  selectLyricLine(index);
                }
              : undefined
          }
          aria-disabled={line.startMs === null || undefined}
          onClick={() =>
            allowSeek &&
            line.startMs !== null &&
            seek(Math.max(0, line.startMs + document.metadata.offsetMs - presentationOffsetMs))
          }
        >
          <span className="lyrics-stage__static-primary">{line.text}</span>
        </button>
      ))}
    </div>
  );
}

export function LyricsViewport({
  document,
  selectLyricLine,
  status,
  isPlaying: isPlayingProp,
  timelineRevision: timelineRevisionProp,
  presentationOffsetMs,
  getPositionMs,
  seek,
  translation,
  romanization,
  wordEffect,
  wordAnimation,
  amll,
  followAnchor,
  align,
  songId: _songId,
  editorGesture = false,
  allowSeek = true,
  onFollowStateChange,
  layoutKey: _layoutKey,
}: {
  document: LyricDocument | null;
  selectLyricLine?: (index: number) => void;
  status: 'idle' | 'loading' | 'ready' | 'error' | 'missing';
  isPlaying: boolean;
  timelineRevision: number;
  presentationOffsetMs: number;
  getPositionMs: () => number;
  seek: (positionMs: number) => void;
  translation: SecondaryLyricVisibility;
  romanization: SecondaryLyricVisibility;
  wordEffect: LyricWordEffect;
  wordAnimation?: LyricWordAnimation;
  amll: AmllSettings;
  followAnchor: number;
  align: 'left' | 'center' | 'right';
  songId: string | null;
  editorGesture?: boolean;
  allowSeek?: boolean;
  onFollowStateChange?: (state: 'active' | 'suspended') => void;
  layoutKey?: string;
}) {
  const { t } = useTranslation('lyrics');
  const reducedMotion = useReducedMotion();
  const runtimePlaying = usePlayerStore((state) => state.isPlaying);
  const runtimeRevision = usePlayerStore((state) => state.timelineRevision);
  const isPlaying = editorGesture ? isPlayingProp : runtimePlaying;
  const timelineRevision = editorGesture ? timelineRevisionProp : runtimeRevision;
  const currentTime = useAmllCurrentTime(
    document,
    getPositionMs,
    presentationOffsetMs,
    timelineRevision,
    isPlaying,
  );
  const chineseScript = useLyricTextScript();
  const model = useMemo(
    () =>
      document ? buildLyricsRenderModel(document, translation, romanization, chineseScript) : null,
    [chineseScript, document, romanization, translation],
  );
  const amllLines = useMemo(() => model?.lines.map(toAmllLyricLine) ?? [], [model]);
  const wordAnimationRoot = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const root = wordAnimationRoot.current;
    if (!root || !wordAnimation || wordEffect !== 'jump' || reducedMotion) return;
    return installWordAnimation(root, wordAnimation);
  }, [wordAnimation, wordEffect, reducedMotion, document, status]);

  useEffect(() => onFollowStateChange?.('active'), [onFollowStateChange]);

  if (status === 'idle') {
    return <LyricsMessage title={t('nothingPlaying')} detail={t('nothingPlayingDetail')} />;
  }
  if (status === 'loading') {
    return <LyricsMessage title={t('loading')} detail={t('loadingDetail')} />;
  }
  if (status === 'error') {
    return <LyricsMessage title={t('unavailable')} detail={t('providerFailed')} />;
  }
  if (!document || status === 'missing') {
    return <LyricsMessage title={t('missing')} detail={t('missingDetail')} />;
  }

  if (document.syncMode === 'unsynchronized' || !model || model.lines.length === 0) {
    return (
      <StaticLyrics
        document={document}
        selectLyricLine={selectLyricLine}
        align={align}
        allowSeek={allowSeek}
        seek={seek}
        presentationOffsetMs={presentationOffsetMs}
      />
    );
  }

  const onLyricLineClick = (event: LyricLineMouseEvent) => {
    if (!allowSeek) return;
    const sourceIndex = model.lines[event.lineIndex]?.sourceLineIndex;
    const sourceLine = sourceIndex === undefined ? undefined : document.lines[sourceIndex];
    if (!sourceLine || sourceLine.startMs === null) return;
    seek(Math.max(0, sourceLine.startMs + document.metadata.offsetMs - presentationOffsetMs));
  };

  // Recreate AMLL's paused word effects on a motion preference change, while
  // the parent retains the current lyric time and playback session.
  const motionKey = wordEffect === 'jump' && !reducedMotion ? 'motion' : 'still';

  return (
    <div
      ref={wordAnimationRoot}
      lang={document.metadata.language}
      className="lyrics-stage__amll"
      data-yaqmc="lyrics-viewport"
      data-align={align}
      data-follow="active"
      data-word-jump={wordEffect === 'jump' && !reducedMotion ? 'true' : 'false'}
      data-word-animation={wordAnimation ? 'custom' : 'default'}
    >
      <LyricPlayer
        key={motionKey}
        className="lyrics-stage__amll-player"
        lyricLines={amllLines}
        currentTime={currentTime}
        isSeeking={false}
        playing={isPlaying}
        alignAnchor="center"
        alignPosition={Math.min(0.9, Math.max(0.1, followAnchor))}
        enableSpring={amll.enableSpring && !reducedMotion}
        enableScale={amll.enableScale && !reducedMotion}
        enableBlur={amll.enableBlur && !reducedMotion}
        hidePassedLines={amll.hidePassedLines}
        wordFadeWidth={amll.wordFadeWidth}
        onLyricLineClick={onLyricLineClick}
        onLyricLineContextMenu={
          selectLyricLine
            ? (event) => {
                const index = model.lines[event.lineIndex]?.sourceLineIndex;
                if (index !== undefined) {
                  event.preventDefault();
                  selectLyricLine(index);
                }
              }
            : undefined
        }
      />
    </div>
  );
}
