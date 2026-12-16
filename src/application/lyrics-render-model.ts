import type { LyricDocument, LyricLine } from '../domain/music';
import { shouldShowLyricSecondary } from './lyrics-presentation';
import type { LyricDisplaySettings, SecondaryLyricVisibility } from './preferences';
import { presentLyricLine } from './lyrics-text';

export interface RenderLyricWord {
  startTimeMs: number;
  endTimeMs: number;
  text: string;
}

/**
 * Platform-neutral lyric presentation line.
 *
 * The AMLL renderer consumes this model so timing, secondary-line visibility, duet mapping and
 * invalid-data filtering stay identical across renderers.
 */
export interface RenderLyricLine {
  sourceLineIndex: number;
  words: RenderLyricWord[];
  translatedLyric: string;
  romanLyric: string;
  startTimeMs: number;
  endTimeMs: number;
  isBackground: boolean;
  isDuet: boolean;
}

export interface LyricsRenderModel {
  lines: RenderLyricLine[];
}

function finiteLineEnd(line: LyricLine): number | null {
  if (line.endMs !== null && Number.isFinite(line.endMs) && line.endMs >= (line.startMs ?? 0)) {
    return line.endMs;
  }
  const wordEnd = line.words.reduce(
    (latest, word) => (Number.isFinite(word.endMs) ? Math.max(latest, word.endMs) : latest),
    Number.NEGATIVE_INFINITY,
  );
  return Number.isFinite(wordEnd) ? wordEnd : null;
}

export function buildLyricsRenderModel(
  document: LyricDocument,
  translation: SecondaryLyricVisibility,
  romanization: SecondaryLyricVisibility,
  chineseScript: LyricDisplaySettings['chineseScript'] = 'original',
): LyricsRenderModel {
  const lines: RenderLyricLine[] = [];

  for (const [sourceLineIndex, originalLine] of document.lines.entries()) {
    const sourceLine = presentLyricLine(originalLine, chineseScript);
    if (sourceLine.startMs === null || !Number.isFinite(sourceLine.startMs)) continue;
    const endMs = finiteLineEnd(sourceLine);
    if (endMs === null) continue;

    const words =
      document.syncMode === 'word' && sourceLine.words.length > 0
        ? sourceLine.words
            .filter(
              (word) =>
                Number.isFinite(word.startMs) &&
                Number.isFinite(word.endMs) &&
                word.endMs >= word.startMs,
            )
            .map((word) => ({
              startTimeMs: Math.round(word.startMs),
              endTimeMs: Math.round(word.endMs),
              text: word.text,
            }))
        : [];

    const timedWords =
      words.length > 0
        ? words
        : [
            {
              startTimeMs: Math.round(sourceLine.startMs),
              endTimeMs: Math.round(endMs),
              text: sourceLine.text,
            },
          ];

    lines.push({
      sourceLineIndex,
      words: timedWords,
      translatedLyric: shouldShowLyricSecondary(
        translation,
        sourceLine.translation,
        sourceLine.text,
        'translation',
      )
        ? (sourceLine.translation ?? '')
        : '',
      romanLyric: shouldShowLyricSecondary(
        romanization,
        sourceLine.romanization,
        sourceLine.text,
        'romanization',
      )
        ? (sourceLine.romanization ?? '')
        : '',
      startTimeMs: Math.round(sourceLine.startMs),
      endTimeMs: Math.round(endMs),
      isBackground: false,
      isDuet: sourceLine.vocalistId === 'response',
    });
  }

  return { lines };
}
