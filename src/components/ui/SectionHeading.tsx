import type { ReactNode } from 'react';

export interface SectionHeadingProps {
  title: ReactNode;
  eyebrow?: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  className?: string;
}

/** In-page section header: optional eyebrow, an h2 and an optional action slot. */
export function SectionHeading({
  title,
  eyebrow,
  description,
  actions,
  className,
}: SectionHeadingProps) {
  return (
    <div className={className ? `section-heading ${className}` : 'section-heading'}>
      <div className="section-heading__copy">
        {eyebrow ? <p className="eyebrow">{eyebrow}</p> : null}
        <h2>{title}</h2>
        {description ? <p className="section-heading__description">{description}</p> : null}
      </div>
      {actions ? <div className="section-heading__actions">{actions}</div> : null}
    </div>
  );
}
