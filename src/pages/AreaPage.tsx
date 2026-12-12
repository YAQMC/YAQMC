import { useTranslation } from 'react-i18next';
import { usePlayerStore } from '../application/player-store';
import type { AreaFeed } from '../domain/music';
import type { AppRoute } from '../application/navigation';
import { CoverCard } from '../components/CoverCard';
import { MediaCard } from '../components/MediaCard';
import { PageHeading } from '../components/ui/PageHeading';
import { SectionHeading } from '../components/ui/SectionHeading';

interface AreaPageProps {
  feed: AreaFeed;
  onNavigate: (route: AppRoute) => void;
}

export function AreaPage({ feed, onNavigate }: AreaPageProps) {
  const { t } = useTranslation('pages', { keyPrefix: 'area' });
  const playTracks = usePlayerStore((state) => state.playTracks);

  return (
    <div className="page standard-page">
      <PageHeading title={feed.title} description={t('subtitle')} />

      {feed.songlists.length > 0 && (
        <section className="content-section">
          <SectionHeading title={t('songlists')} />
          <div className="media-grid media-grid--four">
            {feed.songlists.map((playlist) => (
              <MediaCard
                key={playlist.id}
                item={playlist}
                type="playlist"
                onOpen={() => onNavigate({ page: 'playlist', id: playlist.id })}
                onPlay={(origin) => playTracks(playlist.tracks, undefined, undefined, origin)}
              />
            ))}
          </div>
        </section>
      )}

      {feed.playlists.length > 0 && (
        <section className="content-section">
          <SectionHeading title={t('playlists')} />
          <div className="media-grid media-grid--four">
            {feed.playlists.map((playlist) => (
              <MediaCard
                key={playlist.id}
                item={playlist}
                type="playlist"
                onOpen={() => onNavigate({ page: 'playlist', id: playlist.id })}
                onPlay={(origin) => playTracks(playlist.tracks, undefined, undefined, origin)}
              />
            ))}
          </div>
        </section>
      )}

      {feed.artists.length > 0 && (
        <section className="content-section content-section--last">
          <SectionHeading title={t('artists')} />
          <div className="media-grid media-grid--four">
            {feed.artists.map((artist, index) => (
              <CoverCard
                key={artist.id.trim() || `missing-artist:${index}`}
                title={artist.name}
                subtitle={t('artistLabel')}
                cover={{
                  src: artist.cover,
                  variants: [],
                  alt: artist.name,
                  dominantColor: '#181818',
                }}
                onOpen={
                  artist.id.trim() ? () => onNavigate({ page: 'artist', id: artist.id }) : undefined
                }
                openLabel={t('openArtist', { name: artist.name })}
              />
            ))}
          </div>
        </section>
      )}
    </div>
  );
}
