import {
  Fragment,
  useContext,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from 'react';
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
  /** `spotlight` turns the card into a full-bleed poster with overlaid text and a play button. */
  variant?: 'default' | 'spotlight';
  /** Optional bottom-left caption (e.g. the first track preview) for the `spotlight` variant. */
  caption?: string;
  /** Cards that only carry a 1-track preview must still resolve the whole playlist before playing. */
  previewOnly?: boolean;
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

/**
 * Bottom caption of a spotlight card. Long track names scroll (marquee) instead of
 * being truncated, matching the official mobile client.
 */
function SpotlightCaption({ text }: { text: string }) {
  const ref = useRef<HTMLSpanElement>(null);
  const [scrolling, setScrolling] = useState(false);
  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    const measure = () => setScrolling(element.scrollWidth > element.clientWidth + 1);
    measure();
    if (typeof ResizeObserver !== 'function') return;
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, [text]);
  return (
    <span
      className={`media-card__caption${scrolling ? ' media-card__caption--scroll' : ''}`}
      ref={ref}
    >
      <span className="media-card__caption-inner">
        <span className="media-card__caption-text">{text}</span>
        {scrolling ? (
          <span className="media-card__caption-text" aria-hidden="true">
            {text}
          </span>
        ) : null}
      </span>
    </span>
  );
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
  variant = 'default',
  caption,
  previewOnly = false,
}: MediaCardProps) {
  const { t } = useTranslation('pages', { keyPrefix: 'home' });
  const { t: errors } = useTranslation('errors');
  const provider = useContext(ProviderContext);
  const [loading, setLoading] = useState(false);
  const [failed, setFailed] = useState(false);
  const displayTitle = title ?? item.title;
  const play = () => {
    const origin =
      type === 'song'
        ? undefined
        : {
            title: displayTitle,
            route: { page: type, id: item.id, providerId: provider?.id },
          };
    if (
      !provider ||
      type === 'song' ||
      (!previewOnly && (item as Album | Playlist).tracks.length > 0)
    ) {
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
    { id: 'open', label: t('openItem', { title: displayTitle }), action: onOpen },
    { id: 'play', label: t('playItem', { title: displayTitle }), action: play },
  ];
  const contextMenu = useContextMenu(t('itemActions', { title: displayTitle }), items);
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
  const spotlight = variant === 'spotlight';
  const cover = artwork ?? item.artwork;
  return (
    <article
      className={`media-card media-card--${size}${spotlight ? ' media-card--spotlight' : ''}`}
      tabIndex={0}
      style={spotlight ? ({ '--artwork-color': cover.dominantColor } as CSSProperties) : undefined}
      {...contextMenu.triggerProps}
    >
      {spotlight ? (
        <span className="media-card__glow" aria-hidden="true">
          <Artwork artwork={cover} fallback={artworkFallback} loading="lazy" />
        </span>
      ) : null}
      <div className="media-card__art">
        <button
          type="button"
          className="media-card__open"
          onClick={onOpen}
          aria-label={t('openItem', { title: displayTitle })}
        >
          <Artwork artwork={cover} fallback={artworkFallback} />
        </button>
        <button
          type="button"
          className="media-card__play"
          onClick={play}
          disabled={loading}
          aria-label={t('playItem', { title: displayTitle })}
        >
          <Play size={17} fill="currentColor" />
        </button>
        {spotlight && caption ? <SpotlightCaption text={caption} /> : null}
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
