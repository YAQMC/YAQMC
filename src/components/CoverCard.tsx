import { useTranslation } from 'react-i18next';
import type { Artwork as ArtworkModel } from '../domain/music';
import { Artwork } from './ui/Artwork';

export interface CoverCardProps {
  title: string;
  subtitle?: string;
  /** Either a plain image URL or a full artwork descriptor. */
  cover: string | ArtworkModel;
  onOpen?: () => void;
  openLabel?: string;
  className?: string;
}

function toArtwork(cover: string | ArtworkModel, title: string): ArtworkModel {
  return typeof cover === 'string'
    ? { src: cover, variants: [], alt: title, dominantColor: '#181818' }
    : cover;
}

/**
 * Flat cover card for items that are not catalog entities with playable tracks
 * (categories, podcasts, editorial cards, artist albums, …). Same skeleton as
 * `MediaCard` so grids stay visually identical.
 */
export function CoverCard({
  title,
  subtitle,
  cover,
  onOpen,
  openLabel,
  className,
}: CoverCardProps) {
  const { t } = useTranslation('pages', { keyPrefix: 'home' });
  const artwork = toArtwork(cover, title);
  const label = openLabel ?? t('openItem', { title });
  const classes = ['media-card', 'media-card--cover', className].filter(Boolean).join(' ');

  return (
    <article className={classes} tabIndex={onOpen ? 0 : undefined}>
      <div className="media-card__art">
        {onOpen ? (
          <button type="button" className="media-card__open" onClick={onOpen} aria-label={label}>
            <Artwork artwork={artwork} loading="lazy" purpose="medium" />
          </button>
        ) : (
          <div className="media-card__open">
            <Artwork artwork={artwork} loading="lazy" purpose="medium" />
          </div>
        )}
      </div>
      {onOpen ? (
        <button type="button" className="media-card__meta" onClick={onOpen}>
          <span className="media-card__title">{title}</span>
          {subtitle ? <span className="media-card__subtitle">{subtitle}</span> : null}
        </button>
      ) : (
        <div className="media-card__meta">
          <span className="media-card__title">{title}</span>
          {subtitle ? <span className="media-card__subtitle">{subtitle}</span> : null}
        </div>
      )}
    </article>
  );
}
