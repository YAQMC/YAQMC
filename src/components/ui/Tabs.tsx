import { useRef, type KeyboardEvent, type ReactNode } from 'react';

export interface TabItem<Id extends string> {
  id: Id;
  label: ReactNode;
}

export interface TabsProps<Id extends string> {
  items: readonly TabItem<Id>[];
  activeId: Id;
  onSelect: (id: Id) => void;
  /** Accessible name of the whole tab list. */
  label: string;
  /** Id prefix; each tab becomes `${idPrefix}-${id}`. */
  idPrefix: string;
  /** Panel id (or a mapper) used for `aria-controls`. */
  panelId?: string | ((id: Id) => string);
  variant?: 'underline' | 'segmented';
  className?: string;
}

/**
 * Roving-tabindex tab list with the two visual variants the app actually uses:
 * `underline` for in-page navigation and `segmented` for compact switches.
 */
export function Tabs<Id extends string>({
  items,
  activeId,
  onSelect,
  label,
  idPrefix,
  panelId,
  variant = 'underline',
  className,
}: TabsProps<Id>) {
  const refs = useRef(new Map<Id, HTMLButtonElement | null>());
  const activeIndex = items.findIndex((item) => item.id === activeId);

  const focusTab = (index: number) => {
    const target = items[(index + items.length) % items.length];
    if (!target) return;
    onSelect(target.id);
    refs.current.get(target.id)?.focus();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    const current = items.findIndex((item) => item.id === activeId);
    const index = current < 0 ? 0 : current;
    switch (event.key) {
      case 'ArrowRight':
      case 'ArrowDown':
        event.preventDefault();
        focusTab(index + 1);
        return;
      case 'ArrowLeft':
      case 'ArrowUp':
        event.preventDefault();
        focusTab(index - 1);
        return;
      case 'Home':
        event.preventDefault();
        focusTab(0);
        return;
      case 'End':
        event.preventDefault();
        focusTab(items.length - 1);
        return;
      default:
        return;
    }
  };

  const classes = ['tabs', `tabs--${variant}`, className].filter(Boolean).join(' ');

  return (
    <div className={classes} role="tablist" aria-label={label}>
      {items.map((item) => (
        <button
          key={item.id}
          ref={(element) => {
            refs.current.set(item.id, element);
          }}
          type="button"
          role="tab"
          id={`${idPrefix}-${item.id}`}
          aria-controls={typeof panelId === 'function' ? panelId(item.id) : panelId}
          aria-selected={item.id === activeId}
          tabIndex={item.id === activeId || (activeIndex < 0 && item === items[0]) ? 0 : -1}
          className="tabs__tab"
          onClick={() => onSelect(item.id)}
          onKeyDown={onKeyDown}
        >
          {item.label}
        </button>
      ))}
    </div>
  );
}
