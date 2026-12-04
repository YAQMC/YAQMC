import { fireEvent, render, screen } from '@testing-library/react';
import { expect, it, vi } from 'vitest';
import { allSongs, lyricsBySong } from '../providers/fake/fixtures';
import { LyricExcerptDialog } from './LyricExcerptDialog';
const copy = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));
vi.mock('../application/yaqmc-runtime', () => ({
  getHostBridge: () => ({ clipboard: { writeText: copy } }),
}));

it('copies just the checked lines in document order with the requested credits', async () => {
  const lyrics = lyricsBySong['quiet-light']!;
  const song = allSongs.find((entry) => entry.id === lyrics.songId)!;
  render(<LyricExcerptDialog lyrics={lyrics} song={song} initial={1} onClose={() => {}} />);
  fireEvent.click(screen.getByRole('checkbox', { name: lyrics.lines[0]!.text }));
  fireEvent.click(screen.getByRole('checkbox', { name: 'Song and artist' }));
  fireEvent.click(screen.getByRole('button', { name: 'Copy lyric lines' }));
  expect(await screen.findByText('Copied')).toBeVisible();
  expect(copy).toHaveBeenCalledWith(
    `${lyrics.lines[0]!.text}\n${lyrics.lines[1]!.text}\n— ${song.title} · ${song.artists.map((artist) => artist.name).join(', ')}`,
  );
});
