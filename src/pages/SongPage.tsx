import { Play } from 'lucide-react';
import type { CSSProperties } from 'react';
import { useTranslation } from 'react-i18next';
import { usePlayerStore } from '../application/player-store';
import type { Song } from '../domain/music';
import { formatDuration } from '../utils/format';
import { EntityLink } from '../components/EntityLink';
import { Artwork } from '../components/ui/Artwork';
import { FavoriteButton } from '../components/FavoriteButton';
import { SongActionsMenu } from '../components/SongActionsMenu';
import { PluginSongBadges } from '../components/PluginSongBadges';
import { CommentsButton } from '../components/CommentsPanel';

export function SongPage({ song }: { song: Song }) {
  const { t } = useTranslation('pages', { keyPrefix: 'song' });
  const playTracks = usePlayerStore((state) => state.playTracks);

  return (
    <div className="page detail-page song-page">
      <section
        className="detail-hero"
        style={{ '--detail-color': song.artwork.dominantColor } as CSSProperties}
      >
        <Artwork
          artwork={song.artwork}
          provider={song.provider}
          className="detail-hero__art"
          loading="eager"
          purpose="large"
        />
        <div className="detail-hero__copy">
          <p className="eyebrow">{t('eyebrow')}</p>
          <h1>{song.title}</h1>
          <PluginSongBadges song={song} />
          <div className="song-page__artists">
            {song.artists.map((artist, index) => (
              <span key={artist.id.trim() || `missing-artist:${index}`}>
                {index > 0 && <span aria-hidden="true"> · </span>}
                <EntityLink entity="artist" id={artist.id} className="detail-hero__artist">
                  {artist.name}
                </EntityLink>
              </span>
            ))}
          </div>
          <p className="song-page__album">
            <EntityLink entity="album" id={song.album.id} className="detail-hero__artist">
              {song.album.title}
            </EntityLink>
          </p>
          <p className="detail-hero__meta">
            {t('trackNumber', { number: song.trackNumber })} <span>·</span> {t('duration')}:{' '}
            {formatDuration(song.durationMs)} <span>·</span>{' '}
            {t('quality', { quality: song.quality })}
          </p>
          <div className="detail-hero__actions">
            <CommentsButton song={song} />
            <button
              type="button"
              className="button button--primary"
              onClick={() => playTracks([song], undefined, false)}
            >
              <Play size={16} fill="currentColor" />
              {t('play')}
            </button>
            <FavoriteButton track={song} size="medium" iconSize={18} />
            <SongActionsMenu
              track={song}
              label={t('more')}
              className="detail-hero__icon-action"
              size="medium"
            />
          </div>
        </div>
      </section>
      <footer className="detail-footer">
        <span>{t('playbackNote')}</span>
      </footer>
    </div>
  );
}
