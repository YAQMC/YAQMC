import { useMemo, useState } from 'react';
import { ChevronDown, ChevronRight, LoaderCircle, LogIn, Music2 } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type {
  AccountListeningPower,
  AccountListeningPowerFriend,
  AccountListeningStatistics,
  AccountListeningStatisticsCard,
  AccountListeningStatisticsGene,
  AccountListeningStatisticsTrait,
  AccountListeningStatisticsDetailRequest,
  AccountSnapshot,
} from '@yaqmc/client';
import type {
  OfficialStatisticsDetailResource,
  OfficialStatisticsOverviewResource,
} from '../application/official-statistics-runtime';
import { useAccountAvatarUrl } from '../application/account-identity';
import { formatTotalDuration } from '../utils/format';
import { AccountAvatar } from './AccountAvatar';
import { Artwork } from './ui/Artwork';
import { EmptyState } from './ui/EmptyState';
import { LoadingState } from './ui/LoadingState';
import { PluginDialog } from './PluginDialog';
import { TrackList } from './TrackList';

interface OfficialStatisticsTabProps {
  accountState: AccountSnapshot['state'];
  resource: OfficialStatisticsOverviewResource;
  details: Record<string, OfficialStatisticsDetailResource>;
  onLogin: () => void;
  onRefresh: () => Promise<unknown>;
  onLoadDetail: (
    cardId: string,
    request: AccountListeningStatisticsDetailRequest,
  ) => Promise<unknown>;
}

export function OfficialStatisticsTab({
  accountState,
  resource,
  details,
  onLogin,
  onRefresh,
  onLoadDetail,
}: OfficialStatisticsTabProps) {
  const { t } = useTranslation('pages');
  const { t: common } = useTranslation('common');
  const [selection, setSelection] = useState<{
    card: AccountListeningStatisticsCard;
    statistics: AccountListeningStatistics;
  } | null>(null);

  if (accountState === 'restoring-session') {
    return <LoadingState label={t('statistics.official.restoring')} />;
  }

  if (accountState !== 'authenticated') {
    return (
      <EmptyState
        icon={<LogIn size={22} />}
        title={t('statistics.official.loginTitle')}
        description={t('statistics.official.loginBody')}
        action={
          <button type="button" className="button button--primary" onClick={onLogin}>
            <LogIn size={16} />
            {t('statistics.official.loginAction')}
          </button>
        }
      />
    );
  }

  if ((resource.status === 'idle' || resource.status === 'loading') && !resource.data) {
    return <LoadingState label={t('statistics.official.loading')} />;
  }

  if (resource.status === 'error' && !resource.data) {
    return (
      <EmptyState
        icon={<Music2 size={22} />}
        tone="error"
        title={t('statistics.official.loadFailed')}
        description={resource.error || t('statistics.official.loadFailed')}
        action={
          <button
            type="button"
            className="button button--secondary"
            onClick={() => void onRefresh()}
          >
            {common('retry')}
          </button>
        }
      />
    );
  }

  if (!resource.data) return null;

  const statistics = resource.data;
  const selectedCard =
    resource.status === 'ready' && selection?.statistics === statistics ? selection.card : null;
  const power = statistics.power ?? null;
  const hasProfile = statistics.profile.rows.some((row) => row.cards.length > 0);
  const hasGene = hasMusicGeneContent(statistics.musicGene);
  if (!power && !hasProfile && !hasGene) {
    return (
      <EmptyState
        icon={<Music2 size={22} />}
        title={t('statistics.official.emptyTitle')}
        description={t('statistics.official.emptyBody')}
        action={
          <button
            type="button"
            className="button button--secondary"
            onClick={() => void onRefresh()}
          >
            {common('retry')}
          </button>
        }
      />
    );
  }

  const openCard = (card: AccountListeningStatisticsCard) => {
    if (!card.expandable) return;
    setSelection({ card, statistics });
    if (details[card.id]) return;
    void onLoadDetail(card.id, detailRequest(card));
  };

  const retryDetail = () => {
    if (!selectedCard) return;
    void onLoadDetail(selectedCard.id, detailRequest(selectedCard));
  };

  return (
    <>
      {resource.status === 'error' && (
        <div className="statistics-page__notice statistics-page__notice--error" role="alert">
          <span>{t('statistics.official.loadFailed')}</span>
          <button type="button" onClick={() => void onRefresh()}>
            {common('retry')}
          </button>
        </div>
      )}

      <div className="official-statistics">
        {power && <ListeningPowerOverview power={power} />}
        {(hasGene || power) && (
          <div
            className={`official-statistics__layout${
              hasGene && power ? ' official-statistics__layout--split' : ''
            }`}
          >
            {hasGene && <MusicGeneSection gene={statistics.musicGene} />}
            {power && <FriendRankSection rank={power.friendRank} />}
          </div>
        )}
        {hasProfile && <ListeningProfileSection rows={statistics.profile.rows} onOpen={openCard} />}
      </div>

      {selectedCard && (
        <OfficialStatisticsDetailDialog
          card={selectedCard}
          detail={details[selectedCard.id]}
          onClose={() => setSelection(null)}
          onRetry={retryDetail}
        />
      )}
    </>
  );
}

function hasMusicGeneContent(gene: AccountListeningStatisticsGene): boolean {
  return Boolean(
    gene.description.trim() ||
    gene.monthlyPlayCounts.length ||
    gene.ages.length ||
    gene.bpm.label.trim() ||
    gene.mbti.label.trim() ||
    gene.timePreference.label.trim() ||
    gene.characterColor.label.trim() ||
    gene.genres.length ||
    gene.singers.length ||
    gene.statuses.length ||
    gene.grooving.label.trim() ||
    gene.slowDegree?.label.trim(),
  );
}

function detailRequest(
  card: AccountListeningStatisticsCard,
): AccountListeningStatisticsDetailRequest {
  return { cmd: card.cmd, tjReport: card.tjReport, ext: card.ext };
}

function ListeningPowerOverview({ power }: { power: AccountListeningPower }) {
  const { t, i18n } = useTranslation('pages');
  const number = useMemo(() => new Intl.NumberFormat(i18n.language), [i18n.language]);
  const formatSeconds = (seconds: number) =>
    formatTotalDuration(Math.max(0, seconds) * 1_000, i18n.language);
  const level = power.level;
  const levelLabel =
    level.name || t('statistics.official.soundPowerLevelFallback', { level: level.level });
  const progress = level.reachMaxLevel
    ? 100
    : level.nextValue > 0
      ? Math.max(0, Math.min(100, (level.value / level.nextValue) * 100))
      : 0;
  const hugeVip = power.isHugeVip || level.isHugeVip;

  return (
    <section
      className="official-statistics__overview"
      aria-labelledby="official-listening-power-title"
    >
      <header className="official-statistics__section-head">
        <div>
          <h2 id="official-listening-power-title">{t('statistics.official.soundPower')}</h2>
          <p>{t('statistics.official.soundPowerDescription')}</p>
        </div>
      </header>

      <div className="official-statistics__summary">
        <article className="official-statistics__summary-card">
          <span>{t('statistics.official.todayListenTime')}</span>
          <strong>{formatSeconds(power.todayListenTimeSeconds)}</strong>
          <small>{t('statistics.official.todayListenTimeHint')}</small>
        </article>
        <article className="official-statistics__summary-card">
          <span>
            {t('statistics.official.soundPowerLevel')}
            {hugeVip && <em>{t('statistics.official.hugeVip')}</em>}
          </span>
          <strong>{levelLabel}</strong>
          <small>
            {level.reachMaxLevel
              ? t('statistics.official.soundPowerMaxLevel')
              : `${number.format(level.value)} / ${number.format(level.nextValue)}`}
          </small>
          <div
            className="official-statistics__status-track"
            role="progressbar"
            aria-label={t('statistics.official.soundPowerLevelProgress', { name: levelLabel })}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(progress)}
          >
            <i style={{ width: `${progress}%` }} />
          </div>
        </article>
        <article className="official-statistics__summary-card">
          <span>{t('statistics.official.medalCount')}</span>
          <strong>{number.format(power.medalNum)}</strong>
        </article>
      </div>

      {power.equities.length > 0 && (
        <div className="official-statistics__equities">
          <h3>{t('statistics.official.soundPowerEquities')}</h3>
          <div className="official-statistics__tags">
            {power.equities.map((equity, index) => (
              <span
                className="official-statistics__tag"
                key={`${equity.eType}-${equity.name}-${index}`}
                title={equity.scheme || undefined}
              >
                {equity.name}
              </span>
            ))}
          </div>
        </div>
      )}
    </section>
  );
}

function FriendRankSection({ rank }: { rank: AccountListeningPower['friendRank'] }) {
  const { t, i18n } = useTranslation('pages');
  const [expanded, setExpanded] = useState(false);
  const formatSeconds = (seconds: number) =>
    formatTotalDuration(Math.max(0, seconds) * 1_000, i18n.language);
  const isSelf = (friend: AccountListeningPowerFriend) =>
    rank.myRankNo > 0 && friend.rankNo === rank.myRankNo;
  const foldedEntries = rank.entries.filter(
    (friend) => friend.playTimeSeconds <= 0 && !isSelf(friend),
  );
  const visibleEntries = expanded
    ? rank.entries
    : rank.entries.filter((friend) => friend.playTimeSeconds > 0 || isSelf(friend));

  return (
    <section
      className="official-statistics__panel official-statistics__friend-rank"
      aria-labelledby="official-friend-rank-title"
    >
      <header className="official-statistics__panel-head">
        <div>
          <h2 id="official-friend-rank-title">{t('statistics.official.friendRank')}</h2>
          {rank.myRankNo > 0 && rank.entries.length > 0 && (
            <p>
              {t('statistics.official.friendRankMine', {
                rank: rank.myRankNo,
                duration: formatSeconds(rank.myPlayTimeSeconds),
              })}
            </p>
          )}
        </div>
      </header>
      {rank.entries.length === 0 ? (
        <p className="official-statistics__rank-empty">
          {t('statistics.official.friendRankEmpty')}
        </p>
      ) : (
        <>
          {visibleEntries.length > 0 && (
            <ol className="official-statistics__rank-list">
              {visibleEntries.map((friend) => (
                <FriendRankEntry
                  key={`${friend.uin}-${friend.rankNo}`}
                  friend={friend}
                  formatTime={formatSeconds}
                />
              ))}
            </ol>
          )}
          {foldedEntries.length > 0 && (
            <button
              type="button"
              className="official-statistics__rank-toggle"
              aria-expanded={expanded}
              onClick={() => setExpanded((value) => !value)}
            >
              {expanded
                ? t('statistics.official.friendRankCollapse')
                : t('statistics.official.friendRankExpand', { count: foldedEntries.length })}
              <ChevronDown size={14} aria-hidden="true" />
            </button>
          )}
        </>
      )}
    </section>
  );
}

function FriendRankEntry({
  friend,
  formatTime,
}: {
  friend: AccountListeningPowerFriend;
  formatTime: (seconds: number) => string;
}) {
  const avatarUrl = useAccountAvatarUrl(friend.pic || null, null);
  const initial = Array.from(friend.nick.trim())[0] ?? '?';
  return (
    <li className="official-statistics__rank-item">
      <span className="official-statistics__rank-no">{friend.rankNo}</span>
      <AccountAvatar
        className="official-statistics__rank-avatar"
        identity={{ avatarUrl, label: friend.nick, initial }}
      />
      <span className="official-statistics__rank-name">{friend.nick}</span>
      {friend.powerName && (
        <small className="official-statistics__rank-power">{friend.powerName}</small>
      )}
      <strong className="official-statistics__rank-time">
        {formatTime(friend.playTimeSeconds)}
      </strong>
    </li>
  );
}

function MusicGeneSection({ gene }: { gene: AccountListeningStatisticsGene }) {
  const { t, i18n } = useTranslation('pages');
  const number = useMemo(() => new Intl.NumberFormat(i18n.language), [i18n.language]);
  const maxPlays = Math.max(1, ...gene.monthlyPlayCounts.map((entry) => entry.playCount));
  const hasChart = gene.monthlyPlayCounts.length > 0;

  return (
    <section className="official-statistics__panel" aria-labelledby="official-music-gene-title">
      <header className="official-statistics__panel-head">
        <div>
          <h2 id="official-music-gene-title">{t('statistics.official.musicGene')}</h2>
          {hasChart && (
            <p>
              {t('statistics.official.monthlyPlays', {
                count: gene.monthlyPlayCounts.length,
              })}
            </p>
          )}
        </div>
      </header>

      {gene.description && <p className="official-statistics__description">{gene.description}</p>}

      {hasChart && (
        <div
          className="official-statistics__months"
          role="img"
          aria-label={t('statistics.official.monthlyPlaysDescription')}
        >
          {gene.monthlyPlayCounts.map((entry, index) => (
            <div className="official-statistics__month" key={`${entry.month}-${index}`}>
              <span>{number.format(entry.playCount)}</span>
              <div className="official-statistics__month-track">
                <i
                  style={{
                    height: `${Math.max(5, (Math.max(0, entry.playCount) / maxPlays) * 100)}%`,
                  }}
                />
              </div>
              <small>{t('statistics.official.monthLabel', { month: entry.month })}</small>
            </div>
          ))}
        </div>
      )}

      <div className="official-statistics__facts official-statistics__facts--gene">
        {gene.ages.map((age, index) => (
          <GeneFact
            key={`age-${age.label}-${index}`}
            label={t('statistics.official.age')}
            value={age.label}
            description={age.slogan || age.keyword}
            meta={age.changeAgeTag || undefined}
          />
        ))}
        {gene.bpm.label && (
          <GeneFact
            label={t('statistics.official.bpm')}
            value={`${gene.bpm.minScore}–${gene.bpm.maxScore} BPM`}
            description={gene.bpm.slogan || gene.bpm.keyword}
            meta={gene.bpm.label}
          />
        )}
        {gene.mbti.label && (
          <GeneFact
            label={t('statistics.official.mbti')}
            value={gene.mbti.label}
            description={gene.mbti.slogan || gene.mbti.keyword}
            meta={gene.mbti.englishLabel || undefined}
          />
        )}
        {gene.timePreference.label && (
          <GeneFact
            label={t('statistics.official.timePreference')}
            value={gene.timePreference.label}
            description={gene.timePreference.slogan || gene.timePreference.keyword}
          />
        )}
        {gene.characterColor.label && (
          <GeneFact
            label={t('statistics.official.characterColor')}
            value={gene.characterColor.label}
            description={gene.characterColor.slogan || gene.characterColor.keyword}
          />
        )}
        {gene.grooving.label && (
          <GeneFact
            label={t('statistics.official.grooving')}
            value={gene.grooving.label}
            description={gene.grooving.slogan || gene.grooving.keyword}
            meta={gene.grooving.level > 0 ? String(gene.grooving.level) : undefined}
          />
        )}
        {gene.slowDegree?.label && (
          <GeneFact
            label={t('statistics.official.slowDegree')}
            value={gene.slowDegree.label}
            description={gene.slowDegree.slogan || gene.slowDegree.keyword}
          />
        )}
      </div>

      {(gene.genres.length > 0 || gene.singers.length > 0) && (
        <div className="official-statistics__tag-groups">
          <TraitGroup title={t('statistics.official.genres')} traits={gene.genres} />
          <TraitGroup title={t('statistics.official.singers')} traits={gene.singers} />
        </div>
      )}

      {gene.statuses.length > 0 && (
        <div className="official-statistics__status-section">
          <h3>{t('statistics.official.statusIndex')}</h3>
          <div className="official-statistics__statuses">
            {gene.statuses.map((status, index) => {
              const value = Math.max(0, Math.min(100, status.value));
              return (
                <div className="official-statistics__status" key={`${status.key}-${index}`}>
                  <div className="official-statistics__status-head">
                    <span>{status.label || status.key}</span>
                    <strong>
                      {number.format(status.value)}
                      <small>
                        {status.change > 0
                          ? ` +${status.change}`
                          : status.change < 0
                            ? ` ${status.change}`
                            : ''}
                      </small>
                    </strong>
                  </div>
                  <div
                    className="official-statistics__status-track"
                    role="progressbar"
                    aria-label={status.label || status.key}
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={value}
                  >
                    <i style={{ width: `${value}%` }} />
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </section>
  );
}

function GeneFact({
  label,
  value,
  description,
  meta,
}: {
  label: string;
  value: string;
  description?: string;
  meta?: string;
}) {
  return (
    <article className="official-statistics__fact">
      <span>{label}</span>
      <strong>{value}</strong>
      {description && <p>{description}</p>}
      {meta && <small>{meta}</small>}
    </article>
  );
}

function TraitGroup({
  title,
  traits,
}: {
  title: string;
  traits: AccountListeningStatisticsTrait[];
}) {
  if (traits.length === 0) return null;
  return (
    <div className="official-statistics__tag-group">
      <h3>{title}</h3>
      <div className="official-statistics__tags">
        {traits.map((traitValue, index) => (
          <span
            className="official-statistics__tag"
            key={`${traitValue.id}-${traitValue.label}-${index}`}
            title={traitValue.slogan || traitValue.keyword}
          >
            {traitValue.label}
          </span>
        ))}
      </div>
    </div>
  );
}

function ListeningProfileSection({
  rows,
  onOpen,
}: {
  rows: AccountListeningStatistics['profile']['rows'];
  onOpen: (card: AccountListeningStatisticsCard) => void;
}) {
  const { t } = useTranslation('pages');
  return (
    <section className="official-statistics__profile" aria-labelledby="official-profile-title">
      <header className="official-statistics__panel-head">
        <div>
          <h2 id="official-profile-title">{t('statistics.official.profile')}</h2>
          <p>{t('statistics.official.profileDescription')}</p>
        </div>
      </header>
      {rows.map((row, rowIndex) => (
        <section className="official-statistics__row" key={`${row.title}-${rowIndex}`}>
          <h3>{row.title}</h3>
          <div className="official-statistics__cards">
            {row.cards.map((card) => (
              <ProfileCard key={card.id} card={card} onOpen={onOpen} />
            ))}
          </div>
        </section>
      ))}
    </section>
  );
}

function ProfileCard({
  card,
  onOpen,
}: {
  card: AccountListeningStatisticsCard;
  onOpen: (card: AccountListeningStatisticsCard) => void;
}) {
  const { t } = useTranslation('pages');
  const content = (
    <>
      <Artwork
        artwork={card.cover}
        className="official-statistics-card__art"
        purpose="medium"
        fallback={<Music2 size={28} />}
      />
      <span className="official-statistics-card__copy">
        <strong>{card.title}</strong>
        {card.subtitle && card.subtitle !== card.title && <span>{card.subtitle}</span>}
        <span className="official-statistics-card__meta">
          {card.year > 0 && <small>{t('statistics.official.year', { year: card.year })}</small>}
          {card.trackCount > 0 && (
            <small>{t('statistics.official.trackCount', { count: card.trackCount })}</small>
          )}
          {card.expandable && <ChevronRight size={15} aria-hidden="true" />}
        </span>
      </span>
    </>
  );

  if (!card.expandable) {
    return (
      <article className="official-statistics-card official-statistics-card--static">
        {content}
      </article>
    );
  }

  return (
    <button
      type="button"
      className="official-statistics-card"
      aria-label={t('statistics.official.openCard', { title: card.title })}
      onClick={() => onOpen(card)}
    >
      {content}
    </button>
  );
}

function OfficialStatisticsDetailDialog({
  card,
  detail,
  onClose,
  onRetry,
}: {
  card: AccountListeningStatisticsCard;
  detail?: OfficialStatisticsDetailResource;
  onClose: () => void;
  onRetry: () => void;
}) {
  const { t } = useTranslation('pages');
  const { t: common } = useTranslation('common');
  const title = detail?.data?.title || card.title;
  const subtitle = detail?.data?.subtitle || card.subtitle;
  const tracks = detail?.data?.tracks;
  const loading = !detail || (detail.status === 'loading' && !detail.data);

  return (
    <PluginDialog label={title} closeLabel={common('close')} wide onClose={onClose}>
      <div className="official-statistics-detail">
        <header className="official-statistics-detail__header">
          <Artwork
            artwork={detail?.data?.cover ?? card.cover}
            className="official-statistics-detail__art"
            purpose="medium"
            fallback={<Music2 size={24} />}
          />
          <div>
            <h2>{title}</h2>
            {subtitle && <p>{subtitle}</p>}
            {card.trackCount > 0 && (
              <small>{t('statistics.official.trackCount', { count: card.trackCount })}</small>
            )}
          </div>
        </header>

        {loading && (
          <p className="official-statistics-detail__status" role="status">
            <LoaderCircle size={16} className="official-statistics__spinner" />
            {t('statistics.official.detailLoading')}
          </p>
        )}

        {detail?.status === 'error' && (
          <div className="statistics-page__notice statistics-page__notice--error" role="alert">
            <span>
              {t('statistics.official.detailFailed')} {detail.error}
            </span>
            <button type="button" onClick={onRetry}>
              {common('retry')}
            </button>
          </div>
        )}

        {tracks &&
          (tracks.length > 0 ? (
            <TrackList tracks={tracks} showAlbum />
          ) : (
            <EmptyState size="inline" title={t('statistics.official.emptyTracks')} />
          ))}
      </div>
    </PluginDialog>
  );
}
