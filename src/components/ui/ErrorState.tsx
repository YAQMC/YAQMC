import { useTranslation } from 'react-i18next';
import { EmptyState } from './EmptyState';

interface ErrorStateProps {
  title: string;
  message: string;
  onRetry?: () => void;
}

/** Page-level failure: one layout, alert semantics and retry affordance for every route. */
export function ErrorState({ title, message, onRetry }: ErrorStateProps) {
  const { t } = useTranslation('common');
  return (
    <EmptyState
      tone="error"
      titleAs="h1"
      title={title}
      description={message}
      announce="alert"
      action={
        onRetry ? (
          <button type="button" className="button button--primary" onClick={onRetry}>
            {t('retry')}
          </button>
        ) : undefined
      }
    />
  );
}
