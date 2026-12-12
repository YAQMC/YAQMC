import type { ReactNode } from 'react';

export interface EmptyStateProps {
  /** Icon or glyph rendered inside the rounded badge. */
  icon?: ReactNode;
  /** Omit when the surrounding page heading already states the problem. */
  title?: ReactNode;
  description?: ReactNode;
  /** Primary action, usually a `button.button--primary`. */
  action?: ReactNode;
  tone?: 'default' | 'error';
  /** `page` reserves vertical space; `inline` sits inside an existing section. */
  size?: 'page' | 'inline';
  titleAs?: 'h1' | 'h2' | 'h3';
  /** Announce the state to assistive tech (`alert` also implies an error tone). */
  announce?: 'status' | 'alert';
  className?: string;
}

/** Shared empty / error state: badge, headline, body copy and one action. */
export function EmptyState({
  icon,
  title,
  description,
  action,
  tone = 'default',
  size = 'page',
  titleAs = 'h2',
  announce,
  className,
}: EmptyStateProps) {
  const Title = titleAs;
  const classes = [
    'empty-state',
    `empty-state--${size}`,
    tone === 'error' ? 'empty-state--error' : null,
    className,
  ]
    .filter(Boolean)
    .join(' ');
  const role = announce === 'alert' ? 'alert' : announce === 'status' ? 'status' : undefined;
  return (
    <div className={classes} role={role} aria-live={announce === 'status' ? 'polite' : undefined}>
      {icon ? <span className="empty-state__icon">{icon}</span> : null}
      {title ? <Title>{title}</Title> : null}
      {description ? <p>{description}</p> : null}
      {action ? <div className="empty-state__action">{action}</div> : null}
    </div>
  );
}
