import { useEffect, useRef, useState, type FormEvent } from 'react';
import { createPortal } from 'react-dom';
import { ChevronDown, Heart, MessageCircle, Reply, X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { useCommentsPanelStore } from '../application/comments-panel-store';
import { useSongComments } from '../application/song-comments';
import { useSafeArtworkSource } from '../application/artwork-source';
import type { CommentSort, Song, SongComment } from '../domain/music';
import { IconButton } from './ui/IconButton';
import '../styles/comments.css';

function isLoginError(error: unknown): boolean {
  if (!error || typeof error !== 'object' || !('code' in error)) return false;
  return error.code === 'authentication-expired' || error.code === 'authorization-rejected';
}

function CommentAvatar({ comment, song }: { comment: SongComment; song: Song }) {
  const [failed, setFailed] = useState<string | null>(null);
  const source = useSafeArtworkSource(
    comment.avatarUrl?.startsWith('https://') ? comment.avatarUrl : null,
    { provider: song.provider, pendingRemote: 'hide' },
  );
  return source && source !== failed ? (
    <img
      src={source}
      alt=""
      loading="lazy"
      referrerPolicy="no-referrer"
      onError={() => setFailed(source)}
    />
  ) : (
    Array.from(comment.author)[0] || '♪'
  );
}

function CommentLike({
  comment,
  writesSupported,
  onToggleLike,
}: {
  comment: SongComment;
  writesSupported: boolean;
  onToggleLike?: (comment: SongComment) => Promise<unknown>;
}) {
  const { t, i18n } = useTranslation('lyrics', { keyPrefix: 'comments' });
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<'login' | 'failed' | null>(null);
  const count = new Intl.NumberFormat(i18n.resolvedLanguage, {
    notation: 'compact',
  }).format(comment.likedCount);
  if (!writesSupported || !onToggleLike) {
    return (
      <span className="song-comment__likes" aria-label={t('likes', { count: comment.likedCount })}>
        <Heart size={13} aria-hidden="true" />
        {count}
      </span>
    );
  }
  return (
    <span className="song-comment__likes-wrap">
      <button
        type="button"
        className="song-comment__likes song-comment__likes--button"
        aria-pressed={Boolean(comment.isLiked)}
        aria-label={t(comment.isLiked ? 'unlike' : 'like')}
        disabled={pending}
        onClick={async () => {
          setError(null);
          setPending(true);
          try {
            await onToggleLike(comment);
          } catch (failure) {
            setError(isLoginError(failure) ? 'login' : 'failed');
          } finally {
            setPending(false);
          }
        }}
      >
        <Heart size={13} fill={comment.isLiked ? 'currentColor' : 'none'} aria-hidden="true" />
        {count}
      </button>
      {error && (
        <span className="song-comment__error" role="alert">
          {t(error === 'login' ? 'loginRequired' : 'likeFailed')}
        </span>
      )}
    </span>
  );
}

function CommentRow({
  comment,
  song,
  repliesSupported,
  writesSupported = false,
  reply = false,
  onReply,
  onToggleLike,
  refreshToken = 0,
}: {
  comment: SongComment;
  song: Song;
  repliesSupported: boolean;
  writesSupported?: boolean;
  reply?: boolean;
  onReply?: (comment: SongComment) => void;
  onToggleLike?: (comment: SongComment) => Promise<unknown>;
  refreshToken?: number;
}) {
  const { t, i18n } = useTranslation('lyrics', { keyPrefix: 'comments' });
  const [expanded, setExpanded] = useState(false);
  const [replies, setReplies] = useState(false);
  const row = useRef<HTMLElement>(null);
  const [nearViewport, setNearViewport] = useState(
    () => typeof IntersectionObserver !== 'function',
  );
  useEffect(() => {
    if (!row.current) return;
    if (typeof IntersectionObserver !== 'function') return;
    const observer = new IntersectionObserver(
      (entries) => {
        const entry = entries.at(-1);
        if (entry) setNearViewport(entry.isIntersecting);
      },
      { rootMargin: '160px' },
    );
    observer.observe(row.current);
    return () => observer.disconnect();
  }, []);
  const date = typeof comment.timeMs === 'number' ? new Date(comment.timeMs) : null;
  const validDate = date && Number.isFinite(date.getTime()) ? date : null;
  return (
    <article ref={row} className={`song-comment${reply ? ' song-comment--reply' : ''}`}>
      <div className="song-comment__avatar" aria-hidden="true">
        {nearViewport ? (
          <CommentAvatar comment={comment} song={song} />
        ) : (
          Array.from(comment.author)[0] || '♪'
        )}
      </div>
      <div className="song-comment__body">
        <span className="song-comment__author">{comment.author || t('anonymous')}</span>
        <p
          className="song-comment__content"
          data-expanded={expanded || undefined}
          data-collapsible={comment.content.length > 280 || undefined}
        >
          {comment.content}
        </p>
        {comment.content.length > 280 && (
          <button
            type="button"
            className="song-comments__text-button"
            onClick={() => setExpanded(!expanded)}
          >
            {t(expanded ? 'collapse' : 'expand')}
          </button>
        )}
        {comment.replyTo && (
          <blockquote className="song-comment__quote">
            <b>{comment.replyTo.author}</b> · {comment.replyTo.content}
          </blockquote>
        )}
        <div className="song-comment__meta">
          <span className="song-comment__meta-start">
            {validDate && (
              <time dateTime={validDate.toISOString()}>
                {new Intl.DateTimeFormat(i18n.resolvedLanguage, {
                  dateStyle: 'medium',
                }).format(validDate)}
              </time>
            )}
            {comment.location && (
              <span className="song-comment__location">
                {t('ipLocation', { location: comment.location })}
              </span>
            )}
            {writesSupported && onReply && (
              <button
                type="button"
                className="song-comments__text-button song-comment__reply-button"
                onClick={() => onReply(comment)}
              >
                <Reply size={12} aria-hidden="true" />
                {t('reply')}
              </button>
            )}
          </span>
          <CommentLike
            comment={comment}
            writesSupported={writesSupported}
            onToggleLike={onToggleLike}
          />
        </div>
        {!reply && repliesSupported && Boolean(comment.replyCount) && (
          <button
            type="button"
            className="song-comments__text-button song-comment__reply-toggle"
            aria-expanded={replies}
            onClick={() => setReplies(!replies)}
          >
            <span />
            {t(replies ? 'hideReplies' : 'viewReplies', { count: comment.replyCount ?? 0 })}
            <ChevronDown size={13} style={{ transform: replies ? 'rotate(180deg)' : undefined }} />
          </button>
        )}
        {replies && (
          <CommentReplies
            song={song}
            parentId={comment.id}
            onReply={onReply}
            refreshToken={refreshToken}
          />
        )}
      </div>
    </article>
  );
}

function CommentReplies({
  song,
  parentId,
  onReply,
  refreshToken,
}: {
  song: Song;
  parentId: string;
  onReply?: (comment: SongComment) => void;
  refreshToken: number;
}) {
  const { t } = useTranslation('lyrics', { keyPrefix: 'comments' });
  const state = useSongComments(song, true, 'new', parentId);
  const { restart } = state;
  const seenRefresh = useRef(refreshToken);
  useEffect(() => {
    if (seenRefresh.current === refreshToken) return;
    seenRefresh.current = refreshToken;
    if (typeof restart === 'function') restart();
  }, [refreshToken, restart]);
  const writesSupported = Boolean(state.writesSupported);
  return (
    <div
      className="song-comment__replies"
      aria-busy={state.status === 'loading' || state.loadingMore}
    >
      {state.windowStart > 0 && (
        <button className="song-comments__text-button" type="button" onClick={state.restart}>
          {t('backToStart')}
        </button>
      )}
      {state.items.map((comment) => (
        <CommentRow
          key={comment.id}
          comment={comment}
          song={song}
          repliesSupported={false}
          writesSupported={writesSupported}
          reply
          onReply={onReply}
          onToggleLike={
            typeof state.setCommentLiked === 'function'
              ? (target) => state.setCommentLiked(target.id, !target.isLiked)
              : undefined
          }
        />
      ))}
      {state.status === 'loading' && (
        <p className="song-comments__status" role="status">
          {t('loading')}
        </p>
      )}
      {state.status === 'ready' && !state.items.length && (
        <p className="song-comments__status">{t('noReplies')}</p>
      )}
      {state.error ? (
        state.limited ? (
          <p className="song-comments__status" role="alert">
            {t('limited')}
          </p>
        ) : (
          <button className="song-comments__text-button" type="button" onClick={state.retry}>
            {t('retry')}
          </button>
        )
      ) : (
        state.hasMore && (
          <button
            className="song-comments__text-button"
            type="button"
            disabled={state.loadingMore}
            onClick={state.loadMore}
          >
            {t(state.loadingMore ? 'loading' : 'moreReplies')}
          </button>
        )
      )}
    </div>
  );
}

function CommentsDrawer({ song }: { song: Song }) {
  const { t } = useTranslation('lyrics', { keyPrefix: 'comments' });
  const close = useCommentsPanelStore((state) => state.close);
  const [sort, setSort] = useState<CommentSort>('hot');
  const [draft, setDraft] = useState('');
  const [sending, setSending] = useState(false);
  const [composerError, setComposerError] = useState<'login' | 'failed' | null>(null);
  const [replyTarget, setReplyTarget] = useState<SongComment | null>(null);
  const [refreshToken, setRefreshToken] = useState(0);
  const state = useSongComments(song, true, sort);
  const dialog = useRef<HTMLDialogElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const sentinel = useRef<HTMLDivElement>(null);
  const composer = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    const node = dialog.current;
    const previous = document.activeElement;
    node?.showModal?.();
    return () => {
      node?.close?.();
      if (previous instanceof HTMLElement && previous.isConnected) previous.focus();
    };
  }, []);
  useEffect(() => {
    if (replyTarget) composer.current?.focus();
  }, [replyTarget]);
  const canAutoLoad =
    state.status === 'ready' && state.hasMore && !state.loadingMore && !state.error;
  const { loadMore } = state;
  useEffect(() => {
    const root = list.current;
    const target = sentinel.current;
    if (!root || !target || !canAutoLoad || typeof IntersectionObserver !== 'function') return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) loadMore();
      },
      { root, rootMargin: '240px' },
    );
    observer.observe(target);
    return () => observer.disconnect();
  }, [canAutoLoad, loadMore]);
  const writesSupported = Boolean(state.writesSupported);
  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const content = draft.trim();
    if (!content || sending || typeof state.createComment !== 'function') return;
    setSending(true);
    setComposerError(null);
    try {
      await state.createComment(content, replyTarget?.id);
      setDraft('');
      setReplyTarget(null);
      setRefreshToken((value) => value + 1);
    } catch (error) {
      setComposerError(isLoginError(error) ? 'login' : 'failed');
    } finally {
      setSending(false);
    }
  };
  return (
    <dialog
      ref={dialog}
      className="song-comments-modal"
      aria-labelledby="song-comments-title"
      onCancel={(event) => {
        event.preventDefault();
        close();
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) close();
      }}
      onKeyDown={(event) => {
        event.stopPropagation();
        if (event.key === 'Escape') {
          event.preventDefault();
          close();
        }
      }}
    >
      <section className="song-comments" aria-label={t('title')}>
        <header className="song-comments__header">
          <div>
            <h2 id="song-comments-title">
              {t('title')}
              {state.total !== null && <span>{new Intl.NumberFormat().format(state.total)}</span>}
            </h2>
            <p title={song.title}>
              {song.title} <span>· {song.artists.map((artist) => artist.name).join(' / ')}</span>
            </p>
          </div>
          <IconButton label={t('close')} onClick={close}>
            <X size={20} />
          </IconButton>
        </header>
        <nav className="song-comments__sort" aria-label={t('sort')}>
          {(['hot', 'new'] as const).map((value) => (
            <button
              type="button"
              key={value}
              aria-pressed={sort === value}
              disabled={!state.supportedSorts.includes(value)}
              onClick={() => setSort(value)}
            >
              {t(value)}
            </button>
          ))}
        </nav>
        <div
          ref={list}
          key={sort}
          className="song-comments__list"
          aria-busy={state.status === 'loading'}
        >
          {state.windowStart > 0 && (
            <button className="song-comments__text-button" type="button" onClick={state.restart}>
              {t('backToStart')}
            </button>
          )}
          {state.status === 'loading' && (
            <div className="song-comments__skeleton" role="status" aria-label={t('loading')}>
              {[0, 1, 2, 3].map((index) => (
                <div key={index}>
                  <span />
                  <i />
                  <i />
                </div>
              ))}
            </div>
          )}
          {state.items.map((comment) => (
            <CommentRow
              key={comment.id}
              comment={comment}
              song={song}
              repliesSupported={state.repliesSupported}
              writesSupported={writesSupported}
              onReply={writesSupported ? setReplyTarget : undefined}
              onToggleLike={
                writesSupported && typeof state.setCommentLiked === 'function'
                  ? (target) => state.setCommentLiked(target.id, !target.isLiked)
                  : undefined
              }
              refreshToken={refreshToken}
            />
          ))}
          {(state.status === 'unsupported' ||
            (state.status === 'ready' && !state.items.length)) && (
            <div className="song-comments__empty">
              <MessageCircle size={36} strokeWidth={1.25} />
              <p>{t(state.status === 'unsupported' ? 'unsupported' : 'empty')}</p>
            </div>
          )}
          {state.error && (
            <div className="song-comments__status" role="alert">
              <p>{t(state.limited ? 'limited' : 'failed')}</p>
              {!state.limited && (
                <button className="button button--quiet" type="button" onClick={state.retry}>
                  {t('retry')}
                </button>
              )}
            </div>
          )}
          {!state.error && state.hasMore && (
            <button
              className="song-comments__more"
              type="button"
              disabled={state.loadingMore}
              onClick={state.loadMore}
            >
              {t(state.loadingMore ? 'loading' : 'loadMore')}
              <ChevronDown size={15} />
            </button>
          )}
          <div ref={sentinel} className="song-comments__sentinel" aria-hidden="true" />
        </div>
        {writesSupported ? (
          <form className="song-comments__composer" onSubmit={submit}>
            {replyTarget && (
              <div className="song-comments__reply-target">
                <span>{t('replyTo', { name: replyTarget.author || t('anonymous') })}</span>
                <button
                  type="button"
                  className="song-comments__text-button"
                  onClick={() => setReplyTarget(null)}
                >
                  {t('cancelReply')}
                </button>
              </div>
            )}
            <div className="song-comments__composer-row">
              <textarea
                ref={composer}
                value={draft}
                onChange={(event) => setDraft(event.target.value)}
                placeholder={t('composerPlaceholder')}
                aria-label={t('composerPlaceholder')}
                rows={2}
                maxLength={1000}
                disabled={sending}
              />
              <button
                className="song-comments__send"
                type="submit"
                disabled={sending || !draft.trim()}
              >
                {t(sending ? 'sending' : 'send')}
              </button>
            </div>
            {composerError && (
              <p className="song-comments__composer-error" role="alert">
                {t(composerError === 'login' ? 'loginRequired' : 'sendFailed')}
              </p>
            )}
          </form>
        ) : (
          <footer className="song-comments__footer">
            <MessageCircle size={14} />
            {t('footer')}
          </footer>
        )}
      </section>
    </dialog>
  );
}

export function CommentsPanel() {
  const song = useCommentsPanelStore((state) => state.song);
  return song
    ? createPortal(
        <CommentsDrawer
          key={`${song.provider?.providerId}:${song.provider?.profileId}:${song.id}`}
          song={song}
        />,
        document.fullscreenElement ?? document.body,
      )
    : null;
}

export function CommentsButton({
  song,
  size = 'small',
}: {
  song: Song | null;
  size?: 'small' | 'large';
}) {
  const { t } = useTranslation('lyrics', { keyPrefix: 'comments' });
  const open = useCommentsPanelStore((state) => state.open);
  return (
    <IconButton
      label={t('open')}
      size={size}
      disabled={!song}
      onClick={() => {
        if (song) open(song);
      }}
    >
      <MessageCircle size={18} />
    </IconButton>
  );
}
