import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { LyricPlayer } from '@applemusic-like-lyrics/react';
import type { LyricLine as AmllLyricLine, LyricLineMouseEvent } from '@applemusic-like-lyrics/core';
import { AlignLeft, Music2 } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import {
  buildLyricsRenderModel,
  type RenderLyricLine,
} from '../../application/lyrics-render-model';
import {
  hideNativeLyrics,
  onNativeLyricsSeek,
  showNativeLyrics,
  updateNativeLyrics,
  type NativeLyricsOptions,
} from '../../application/native-lyrics-bridge';
import type {
  AmllSettings,
  LyricWordEffect,
  SecondaryLyricVisibility,
} from '../../application/preferences';
import { isAndroidRuntime } from '../../application/host-capabilities';
import { usePreferencesStore } from '../../application/preferences';
import { useLyricsStageStore } from '../../application/lyrics-stage-machine';
import { useCommentsPanelStore } from '../../application/comments-panel-store';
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
  enabled: boolean,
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

    if (!enabled) return;
    update();
    if (isPlaying) frame = window.requestAnimationFrame(tick);
    return () => {
      if (frame !== null) window.cancelAnimationFrame(frame);
    };
  }, [current, enabled, isPlaying, timelineRevision]);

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
  suspendNative = false,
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
  styleKey,
}: {
  document: LyricDocument | null;
  selectLyricLine?: (index: number) => void;
  status: 'idle' | 'loading' | 'ready' | 'error' | 'missing';
  suspendNative?: boolean;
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
  /** Changes whenever scene CSS the native overlay reads (font, weight, line height, colour) changes. */
  styleKey?: string;
}) {
  const { t } = useTranslation('lyrics');
  const reducedMotion = useReducedMotion();
  const runtimePlaying = usePlayerStore((state) => state.isPlaying);
  const runtimeRevision = usePlayerStore((state) => state.timelineRevision);
  const isPlaying = editorGesture ? isPlayingProp : runtimePlaying;
  const timelineRevision = editorGesture ? timelineRevisionProp : runtimeRevision;
  const isAndroid = isAndroidRuntime();
  const customFonts = usePreferencesStore(
    (state) => Object.keys(state.appearance.scriptFonts).length > 0,
  );
  const useNativeOverlay = isAndroid && !editorGesture && !wordAnimation && !customFonts;
  // The Android overlay reads Media3's clock natively on Choreographer; a WebView rAF clock here
  // would re-render this component every frame for a value nothing consumes.
  const currentTime = useAmllCurrentTime(
    document,
    getPositionMs,
    presentationOffsetMs,
    timelineRevision,
    isPlaying,
    !useNativeOverlay,
  );
  const chineseScript = useLyricTextScript();
  const model = useMemo(
    () =>
      document ? buildLyricsRenderModel(document, translation, romanization, chineseScript) : null,
    [chineseScript, document, romanization, translation],
  );
  const amllLines = useMemo(() => model?.lines.map(toAmllLyricLine) ?? [], [model]);
  const nativeContainerRef = useRef<HTMLDivElement>(null);
  const stage = useLyricsStageStore((s) => s.stage);
  const commentsOpen = useCommentsPanelStore((s) => s.song !== null);
  const nativeShownRef = useRef(false);
  const wordAnimationRoot = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const root = wordAnimationRoot.current;
    if (!root || !wordAnimation || wordEffect !== 'jump' || reducedMotion) return;
    return installWordAnimation(root, wordAnimation);
  }, [wordAnimation, wordEffect, reducedMotion, document, status]);

  const nativeVisible =
    useNativeOverlay &&
    status === 'ready' &&
    Boolean(document) &&
    document?.syncMode !== 'unsynchronized' &&
    (model?.lines.length ?? 0) > 0 &&
    stage === 'open' &&
    !suspendNative &&
    !commentsOpen;
  const documentOffsetMs = document?.metadata.offsetMs ?? 0;
  const nativeOptions = useCallback(
    (el: HTMLElement): NativeLyricsOptions => {
      const scene = el.closest<HTMLElement>('.lyrics-scene');
      const computed = window.getComputedStyle(el);
      const sceneComputed = scene ? window.getComputedStyle(scene) : computed;
      const fontWeight = Number.parseFloat(
        sceneComputed.getPropertyValue('--lyrics-font-weight') || computed.fontWeight,
      );
      const lineHeight = Number.parseFloat(sceneComputed.getPropertyValue('--lyrics-line-height'));
      const foregroundToken = sceneComputed.getPropertyValue('--lyrics-foreground').trim();
      // One hidden probe resolves `color-mix()` to rgb() and measures whether computed font sizes
      // already include the WebView's text zoom (Chromium's text zoom is reflected in them).
      const probe = window.document.createElement('span');
      probe.style.cssText =
        'position:absolute;visibility:hidden;pointer-events:none;font-size:100px';
      if (foregroundToken) probe.style.color = foregroundToken;
      (scene ?? el).appendChild(probe);
      const probeStyle = window.getComputedStyle(probe);
      const zoom = Number.parseFloat(probeStyle.fontSize) / 100;
      const foregroundColor = foregroundToken ? probeStyle.color : computed.color;
      probe.remove();
      const fontSizePx =
        Number.parseFloat(computed.fontSize) / (Number.isFinite(zoom) && zoom > 0 ? zoom : 1);
      return {
        alignAnchor: 'center',
        textAlign: align,
        followAnchor,
        enableSpring: amll.enableSpring && !reducedMotion,
        enableScale: amll.enableScale && !reducedMotion,
        enableBlur: amll.enableBlur && !reducedMotion,
        hidePassedLines: amll.hidePassedLines,
        wordFadeWidth: amll.wordFadeWidth,
        wordEmphasis: wordEffect === 'jump' && !reducedMotion,
        ...(Number.isFinite(fontSizePx) && fontSizePx > 0 ? { lineFontSizePx: fontSizePx } : {}),
        ...(Number.isFinite(lineHeight) && lineHeight > 0 ? { lineHeight } : {}),
        ...(Number.isFinite(fontWeight) && fontWeight > 0 ? { fontWeight } : {}),
        ...(foregroundColor ? { foregroundColor } : {}),
        timingOffsetMs: presentationOffsetMs - documentOffsetMs,
      };
    },
    [align, amll, documentOffsetMs, followAnchor, presentationOffsetMs, reducedMotion, wordEffect],
  );
  // Latest inputs for `pushNative`, so style or lyric changes become in-place updates instead of
  // re-running the show/hide lifecycle (which reloaded lines and flashed the overlay).
  const nativeInputs = useRef({ options: nativeOptions, lines: model?.lines ?? null });
  const nativeSent = useRef<{ lines: RenderLyricLine[] | null; key: string }>({
    lines: null,
    key: '',
  });
  const pushNative = useCallback(() => {
    const el = nativeContainerRef.current;
    const lines = nativeInputs.current.lines;
    if (!el || !lines) return;
    const rect = el.getBoundingClientRect();
    // The overlay is a sibling of the edge-to-edge WebView: CSS viewport coordinates map to
    // the parent's origin after density conversion.
    const bounds = {
      top: Math.max(0, rect.top),
      left: Math.max(0, rect.left),
      width: rect.width,
      height: rect.height,
    };
    if (bounds.width <= 0 || bounds.height <= 0) return;
    const options = nativeInputs.current.options(el);
    const key = JSON.stringify([bounds, options]);
    const sent = nativeSent.current;
    if (!nativeShownRef.current) {
      nativeShownRef.current = true;
      nativeSent.current = { lines, key };
      void showNativeLyrics(bounds, lines, options);
      return;
    }
    if (sent.lines === lines && sent.key === key) return;
    void updateNativeLyrics(bounds, sent.lines === lines ? null : lines, options);
    nativeSent.current = { lines, key };
  }, []);

  useEffect(() => {
    nativeInputs.current = { options: nativeOptions, lines: model?.lines ?? null };
    if (nativeShownRef.current) pushNative();
  }, [model, nativeOptions, pushNative, styleKey]);

  useEffect(() => {
    // The previous run's cleanup has already hidden a shown overlay.
    if (!useNativeOverlay || !nativeVisible) return;
    pushNative();
    const el = nativeContainerRef.current;
    const ro = typeof ResizeObserver !== 'undefined' && el ? new ResizeObserver(pushNative) : null;
    if (el) ro?.observe(el);
    return () => {
      ro?.disconnect();
      nativeShownRef.current = false;
      // This cleanup belongs to the previous render. Read the current modal state so comments
      // immediately remove the sibling native view from drawing and touch dispatch, without a fade.
      void hideNativeLyrics(useCommentsPanelStore.getState().song !== null);
    };
  }, [nativeVisible, pushNative, useNativeOverlay]);

  useEffect(() => {
    if (!useNativeOverlay || !nativeVisible || !allowSeek) return;
    return onNativeLyricsSeek(seek);
  }, [allowSeek, nativeVisible, seek, useNativeOverlay]);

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

  if (useNativeOverlay) {
    return (
      <div
        ref={nativeContainerRef}
        className="lyrics-stage__amll lyrics-stage__amll--native"
        data-align={align}
        style={{ width: '100%', height: '100%', minHeight: 0 }}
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
