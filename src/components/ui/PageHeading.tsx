import type { ReactNode } from 'react';

export interface PageHeadingProps {
  eyebrow?: ReactNode;
  title: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  titleId?: string;
  className?: string;
}

/**
 * The one page header used by every standard page: small uppercase eyebrow, display
 * title, optional description and an optional right-hand action cluster.
 */
export function PageHeading({
  eyebrow,
  title,
  description,
  actions,
  titleId,
  className,
}: PageHeadingProps) {
  return (
    <header className={className ? `page-heading ${className}` : 'page-heading'}>
      <div className="page-heading__copy">
        {eyebrow ? <p className="eyebrow">{eyebrow}</p> : null}
        <h1 id={titleId}>{title}</h1>
        {description ? <p className="page-heading__description">{description}</p> : null}
      </div>
      {actions ? <div className="page-heading__actions">{actions}</div> : null}
    </header>
  );
}
