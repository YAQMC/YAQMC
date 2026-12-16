/// <reference lib="dom" />
import type { Page } from '@playwright/test';

/** Synthetic content is injected into existing stores only in the test runner. */
export async function loadLongPlayerContent(page: Page, synchronized = false): Promise<void> {
  await page.evaluate(
    async ({ synchronized }) => {
      const playerPath = '/src/application/player-store.ts';
      const lyricsPath = '/src/application/lyrics-store.ts';
      const { usePlayerStore } = await import(/* @vite-ignore */ playerPath);
      const { useLyricsStore } = await import(/* @vite-ignore */ lyricsPath);
      const state = usePlayerStore.getState();
      const original = state.queue[state.currentIndex];
      if (!original) throw new Error('Player fixture is not hydrated');
      const song = {
        ...original,
        title: 'An exceptionally long song title — 很长的歌曲名称用于检验横屏控件不能相互覆盖',
        artists: [{ ...original.artists[0], name: 'A long artist name 与另一位很长名字的创作者' }],
      };
      usePlayerStore.setState({ queue: [song], currentIndex: 0, positionMs: 0, isPlaying: false });
      useLyricsStore.setState({
        songId: song.id,
        status: 'ready',
        error: null,
        document: {
          songId: song.id,
          syncMode: synchronized ? 'line' : 'unsynchronized',
          metadata: { sourceLabel: 'Responsive regression fixture', offsetMs: 0 },
          vocalists: [],
          lines: Array.from({ length: 40 }, (_, index) => ({
            id: 'regression-' + index,
            text:
              index === 0
                ? 'First real lyric must remain visible'
                : 'Lyric ' + index + ' — 清晰可读的一行歌词',
            startMs: synchronized ? index * 5000 : null,
            endMs: synchronized ? (index + 1) * 5000 : null,
            words: [],
          })),
        },
      });
    },
    { synchronized },
  );
}
