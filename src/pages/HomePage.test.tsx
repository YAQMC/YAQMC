import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { initialPlayerState, usePlayerStore } from '../application/player-store';
import { homeFeed } from '../providers/fake/fixtures';
import { applyPluginPageCall, clearPluginPageContributions } from '../application/plugin-pages';
import { HomePage } from './HomePage';

describe('HomePage', () => {
  beforeEach(() => {
    usePlayerStore.setState(initialPlayerState);
    clearPluginPageContributions();
  });

  it('applies a plugin Home layout and attributes it', () => {
    applyPluginPageCall('dev.example.layout', 'Layout plugin', 'ui.layout.set', {
      target: 'home',
      order: ['recommended-playlists'],
      hidden: ['radar'],
    });
    const { container } = render(
      <HomePage feed={structuredClone(homeFeed)} onNavigate={vi.fn()} />,
    );

    const headings = [...container.querySelectorAll('.content-section h2')].map(
      (heading) => heading.textContent,
    );
    expect(headings[0]).toBe('Recommended playlists');
    expect(headings).toHaveLength(2);
    expect(container.querySelector('.track-list')).toBeNull();
    expect(screen.getByText('Layout customized by Layout plugin')).toBeVisible();

    clearPluginPageContributions('dev.example.layout');
  });

  it('prefers the provider-supplied recommendation title', () => {
    const feed = structuredClone(homeFeed);
    feed.radarTitle = '大家都在听';
    feed.radarBasedOnSong = 'Sleeping';

    render(<HomePage feed={feed} onNavigate={vi.fn()} />);

    expect(screen.getByRole('heading', { name: '大家都在听' })).toBeVisible();
    expect(screen.queryByRole('heading', { name: /Sleeping/ })).not.toBeInTheDocument();
  });

  it('falls back to the seed-song recommendation title without a provider title', () => {
    const feed = structuredClone(homeFeed);
    feed.radarTitle = null;
    feed.radarBasedOnSong = 'Sleeping';

    render(<HomePage feed={feed} onNavigate={vi.fn()} />);

    expect(screen.getByRole('heading', { name: /Sleeping/ })).toBeVisible();
  });

  it('labels the daily card with the official brand name instead of the provider title', () => {
    const onNavigate = vi.fn();
    const feed = structuredClone(homeFeed);
    const daily = feed.dailySonglist!;
    daily.title = 'Provider supplied daily title';

    render(<HomePage feed={feed} onNavigate={onNavigate} />);

    expect(screen.getByText('Daily 3O')).toBeVisible();
    expect(screen.getByText('Your daily 30 songs')).toBeVisible();
    expect(screen.queryByText('Provider supplied daily title')).not.toBeInTheDocument();
    expect(screen.queryByText('3 tracks')).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Open Daily 3O' }));
    expect(onNavigate).toHaveBeenCalledWith({ page: 'playlist', id: daily.id });
  });

  it('refreshes the feed from the hero heading', () => {
    const onRefresh = vi.fn();
    const feed = structuredClone(homeFeed);
    const { rerender } = render(
      <HomePage feed={feed} onNavigate={vi.fn()} onRefresh={onRefresh} />,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
    expect(onRefresh).toHaveBeenCalledOnce();

    rerender(<HomePage feed={feed} onNavigate={vi.fn()} onRefresh={onRefresh} refreshing />);
    const busy = screen.getByRole('button', { name: 'Updating' });
    expect(busy).toBeDisabled();
    expect(busy).toHaveAttribute('aria-busy', 'true');
  });

  it('uses the official English brand names for the hero cards', () => {
    render(<HomePage feed={structuredClone(homeFeed)} onNavigate={vi.fn()} />);

    expect(screen.getByText('For You')).toBeVisible();
    expect(screen.getByText('Guess you like · immersive radio')).toBeVisible();
    expect(screen.getByText('New Songs')).toBeVisible();
    expect(screen.getByText('Fresh new songs')).toBeVisible();
  });

  it('uses the first daily track artwork for the middle recommendation card', () => {
    const feed = structuredClone(homeFeed);
    const daily = feed.dailySonglist!;
    const expectedSource = daily.tracks[0]!.artwork.src;

    render(<HomePage feed={feed} onNavigate={vi.fn()} />);

    const open = screen.getByRole('button', { name: 'Open Daily 3O' });
    expect(open.querySelector('img')).toHaveAttribute('src', expectedSource);
  });

  it('renders the home shortcut entry cards as extra first-row cards', () => {
    const onNavigate = vi.fn();
    const feed = structuredClone(homeFeed);
    const shortcut = feed.homeShortcuts[0]!;

    render(<HomePage feed={feed} onNavigate={onNavigate} />);

    // 官方入口卡用品牌名作主标题, 服务端下发的歌单名留在副标题里.
    expect(shortcut.title.startsWith('百万收藏')).toBe(true);
    expect(screen.getByText('Top Fav')).toBeVisible();
    expect(screen.getByText('Most collected')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Open Top Fav' }));
    expect(onNavigate).toHaveBeenCalledWith({ page: 'playlist', id: shortcut.id });
  });

  it('labels the artist-roam entry card and falls back for unknown entries', () => {
    const onNavigate = vi.fn();
    const feed = structuredClone(homeFeed);
    const roam = feed.homeShortcuts[1]!;
    const unknown = { ...roam, id: 'playlist-unknown-entry', title: '某个未知入口' };
    feed.homeShortcuts = [roam, unknown];

    render(<HomePage feed={feed} onNavigate={onNavigate} />);

    expect(screen.getByText('Star Mix')).toBeVisible();
    expect(screen.getByText('Artist mix')).toBeVisible();
    expect(screen.getByText('某个未知入口')).toBeVisible();

    fireEvent.click(screen.getByRole('button', { name: 'Open Star Mix' }));
    expect(onNavigate).toHaveBeenCalledWith({ page: 'playlist', id: roam.id });
    fireEvent.click(screen.getByRole('button', { name: 'Open 某个未知入口' }));
    expect(onNavigate).toHaveBeenCalledWith({ page: 'playlist', id: unknown.id });
  });

  it('renders a stable English date cover when daily tracks have no artwork', () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 8, 1, 12, 0, 0));
    try {
      const feed = structuredClone(homeFeed);
      const daily = feed.dailySonglist!;
      daily.tracks = daily.tracks.map((track) => ({
        ...track,
        artwork: { ...track.artwork, src: '', variants: [] },
      }));

      render(<HomePage feed={feed} onNavigate={vi.fn()} />);

      const open = screen.getByRole('button', { name: 'Open Daily 3O' });
      expect(open.querySelector('img')).toBeNull();
      expect(open).toHaveTextContent('SEP');
      expect(open).toHaveTextContent('01');
      expect(open).toHaveTextContent('DAILY MIX');
    } finally {
      vi.useRealTimers();
    }
  });
});
