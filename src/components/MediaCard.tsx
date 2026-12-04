import { Fragment, useContext, useState, type ReactNode } from 'react';
import { ProviderContext } from '../application/provider-context';
import { usePlayerStore } from '../application/player-store';
import { Play } from 'lucide-react';
import type { Album, Artwork as ArtworkModel, Playlist, Song } from '../domain/music';
import { Artwork } from './ui/Artwork';
import { useTranslation } from 'react-i18next';
import type { ContextMenuItem } from './ui/ContextMenu';
import { useContextMenu } from './ui/use-context-menu';
import { EntityLink } from './EntityLink';
import type { PlaybackOrigin } from '../application/navigation';

interface MediaCardProps {
  item: Album | Playlist | Song;
  type: 'album' | 'playlist' | 'song';
  onOpen: () => void;
  onPlay: (origin?: PlaybackOrigin) => void;
  size?: 'regular' | 'wide' | 'hero';
  title?: string;
  subtitle?: string;
  artwork?: ArtworkModel;
  artworkFallback?: ReactNode;
}

function getSubtitle(item: Album | Playlist | Song, type: 'album' | 'playlist' | 'song'): string {
  if (type === 'song') {
    return (item as Song).artists.map((artist) => artist.name).join(', ');
  }

  if (type === 'playlist') {
    return (item as Playlist).owner.displayName;
  }

  const album = item as Album;
  return album.releaseYear > 0 ? `${album.releaseYear} · ${album.artist.name}` : album.artist.name;
}

export function MediaCard({
  item,
  type,
  onOpen,
  onPlay,
  size = 'regular',
  title,
  subtitle,
  artwork,
  artworkFallback,
}: MediaCardProps) {
  const { t } = useTranslation('pages', { keyPrefix: 'home' });
  const { t: errors } = useTranslation('errors');
  const provider = useContext(ProviderContext);
  const [loading, setLoading] = useState(false);
  const [failed, setFailed] = useState(false);
  const play = () => {
    const origin =
      type === 'song'
        ? undefined
        : {
            title: title ?? item.title,
            route: { page: type, id: item.id, providerId: provider?.id },
          };
    if (!provider || type === 'song' || (item as Album | Playlist).tracks.length > 0) {
      onPlay(origin);
      return;
    }
    if (loading) return;
    setLoading(true);
    setFailed(false);
    void (type === 'album' ? provider.getAlbum(item.id) : provider.getPlaylist(item.id))
      .then((collection) =>
        usePlayerStore.getState().playTracks(collection.tracks, undefined, undefined, origin),
      )
      .catch(() => setFailed(true))
      .finally(() => setLoading(false));
  };
  const items: readonly ContextMenuItem[] = [
    { id: 'open', label: t('openItem', { title: item.title }), action: onOpen },
    { id: 'play', label: t('playItem', { title: item.title }), action: play },
  ];
  const contextMenu = useContextMenu(t('itemActions', { title: item.title }), items);
  const displayTitle = title ?? item.title;
  const metadata =
    type === 'playlist' ? (
      <>
        <span className="media-card__title">{displayTitle}</span>
        <span className="media-card__subtitle">{subtitle ?? getSubtitle(item, type)}</span>
      </>
    ) : (
      <>
        <EntityLink entity={type} id={item.id} className="media-card__title">
          {displayTitle}
        </EntityLink>
        <span className="media-card__subtitle">
          {subtitle ??
            (type === 'song' ? (
              (item as Song).artists.map((artist, index) => (
                <Fragment key={`${artist.id || artist.name}-${index}`}>
                  <EntityLink entity="artist" id={artist.id}>
                    {artist.name}
                  </EntityLink>
                  {index < (item as Song).artists.length - 1 ? ', ' : null}
                </Fragment>
              ))
            ) : (
              <>
                {(item as Album).releaseYear > 0 ? (
                  <>
                    <span>{(item as Album).releaseYear}</span>
                    <span aria-hidden="true"> · </span>
                  </>
                ) : null}
                <EntityLink entity="artist" id={(item as Album).artist.id}>
                  {(item as Album).artist.name}
                </EntityLink>
              </>
            ))}
        </span>
      </>
    );
  return (
    <article
      className={`media-card media-card--${size}`}
      tabIndex={0}
      {...contextMenu.triggerProps}
    >
      <div className="media-card__art">
        <button
          type="button"
          className="media-card__open"
          onClick={onOpen}
          aria-label={t('openItem', { title: item.title })}
        >
          <Artwork artwork={artwork ?? item.artwork} fallback={artworkFallback} />
        </button>
        <button
          type="button"
          className="media-card__play"
          onClick={play}
          disabled={loading}
          aria-label={t('playItem', { title: item.title })}
        >
          <Play size={17} fill="currentColor" />
        </button>
      </div>
      {type === 'playlist' ? (
        <button type="button" className="media-card__meta" onClick={onOpen}>
          {metadata}
        </button>
      ) : (
        <div className="media-card__meta">{metadata}</div>
      )}
      {contextMenu.menu}
      {failed && <span role="status">{errors('catalogFailed')}</span>}
    </article>
  );
}
