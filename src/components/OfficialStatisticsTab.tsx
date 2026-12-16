import { useMemo, useState } from 'react';
import { ChevronDown, ChevronRight, LoaderCircle, LogIn, Music2 } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type {
  AccountListeningPower,
  AccountListeningPowerFriend,
  AccountListeningReport,
  AccountListeningReportChartPoint,
  AccountListeningReportModule,
  AccountListeningStatistics,
  AccountListeningStatisticsCard,
  AccountListeningStatisticsDetailRequest,
  AccountSnapshot,
  Artwork as ArtworkModel,
  Song,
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
  const [reportDialog, setReportDialog] = useState<AccountListeningReportTracksDialog | null>(null);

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
  const report = statistics.report ?? null;
  const hasProfile = statistics.profile.rows.some((row) => row.cards.length > 0);
  const hasReport = report !== null && hasListeningReportContent(report);
  if (!power && !hasProfile && !hasReport) {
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
        {report && hasReport && (
          <ListeningReportSection report={report} onOpenTracks={setReportDialog} />
        )}
        {power && <FriendRankSection rank={power.friendRank} />}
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

      {reportDialog && (
        <AccountListeningReportTracksDialog
          dialog={reportDialog}
          onClose={() => setReportDialog(null)}
        />
      )}
    </>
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

interface AccountListeningReportTracksDialog {
  title: string;
  subtitle?: string;
  cover?: ArtworkModel;
  tracks: Song[];
}

interface ReportTile {
  key: string;
  label: string;
  value: string;
  meta?: string;
}

function hasListeningReportContent(report: AccountListeningReport): boolean {
  return Boolean(
    report.user.nick.trim() ||
    report.consecutiveDays > 0 ||
    report.musicAge ||
    report.musicMood ||
    report.listenTime ||
    report.tasteDiversity ||
    report.starCloud ||
    report.monthSong ||
    report.monthArtist ||
    report.lyricKeyword ||
    report.passport ||
    report.hearingHealth ||
    report.recentPlay ||
    (report.todayMoment?.scenes.length ?? 0) > 0 ||
    report.listenProfile ||
    report.tasteSimilarity ||
    report.overview,
  );
}

function signedNumber(value: number, number: Intl.NumberFormat): string {
  const magnitude = number.format(Math.abs(value));
  if (value === 0) return magnitude;
  return value > 0 ? `+${magnitude}` : `-${magnitude}`;
}

function ListeningReportSection({
  report,
  onOpenTracks,
}: {
  report: AccountListeningReport;
  onOpenTracks: (dialog: AccountListeningReportTracksDialog) => void;
}) {
  const { t, i18n } = useTranslation('pages');
  const number = useMemo(() => new Intl.NumberFormat(i18n.language), [i18n.language]);
  const overview = report.overview ?? null;
  const scenes = report.todayMoment?.scenes ?? [];
  const initial = Array.from(report.user.nick.trim())[0] ?? '?';

  const tiles: ReportTile[] = [];
  if (report.musicAge) {
    tiles.push({
      key: 'age',
      label: t('statistics.official.reportAge'),
      value: t('statistics.official.reportYears', { value: report.musicAge.age.toFixed(1) }),
      meta: signedNumber(report.musicAge.diff, number),
    });
  }
  if (report.musicMood) {
    tiles.push({
      key: 'mood',
      label: t('statistics.official.reportMood'),
      value: report.musicMood.mood,
      meta: `${number.format(report.musicMood.ratio)}%`,
    });
  }
  if (report.listenTime) {
    tiles.push({
      key: 'listen-time',
      label: t('statistics.official.reportListenTime'),
      value: formatTotalDuration(report.listenTime.listenTimeMin * 60_000, i18n.language),
      meta: t('statistics.official.reportDiffMinutes', {
        value: signedNumber(report.listenTime.diffMin, number),
      }),
    });
  }
  if (report.tasteDiversity) {
    const { genre, language } = report.tasteDiversity;
    tiles.push({
      key: 'diversity',
      label: t('statistics.official.reportTasteDiversity'),
      value: number.format(report.tasteDiversity.score),
      meta: `${genre.label} ${number.format(genre.value)}/${number.format(genre.totalCount)} · ${language.label} ${number.format(language.value)}/${number.format(language.totalCount)}`,
    });
  }
  if (report.starCloud) {
    tiles.push({
      key: 'star',
      label: t('statistics.official.reportStarCloud'),
      value: report.starCloud.mainNode.name,
      meta: t('statistics.official.reportStarCloudMeta', {
        songs: number.format(report.starCloud.musicCnt),
        added: number.format(report.starCloud.newCnt),
      }),
    });
  }
  if (report.lyricKeyword) {
    tiles.push({
      key: 'lyric',
      label: t('statistics.official.reportLyricKeyword'),
      value: t('statistics.official.reportKeywordCount', {
        count: report.lyricKeyword.cnt,
      }),
    });
  }
  if (report.monthSong) {
    tiles.push({
      key: 'month-song',
      label: t('statistics.official.reportMonthSong'),
      value: t('statistics.official.reportPlayCount', {
        count: report.monthSong.playCnt,
      }),
    });
  }
  if (report.monthArtist) {
    tiles.push({
      key: 'month-artist',
      label: t('statistics.official.reportMonthArtist'),
      value: t('statistics.official.reportMinutes', {
        minutes: number.format(report.monthArtist.listenTimeMin),
      }),
    });
  }
  if (report.passport) {
    tiles.push({
      key: 'passport',
      label: t('statistics.official.reportPassport'),
      value: t('statistics.official.reportPassportValue', {
        visited: number.format(report.passport.visitedCountryCnt),
        total: number.format(report.passport.totalCountryCnt),
      }),
    });
  }
  if (report.hearingHealth) {
    tiles.push({
      key: 'health',
      label: t('statistics.official.reportHearingHealth'),
      value: number.format(report.hearingHealth.healthScore),
      meta: report.hearingHealth.healthSeverity,
    });
  }
  if (report.tasteSimilarity) {
    tiles.push({
      key: 'similarity',
      label: t('statistics.official.reportTasteSimilarity'),
      value: `${number.format(report.tasteSimilarity.similarity)}%`,
    });
  }
  if (report.recentPlay) {
    tiles.push({
      key: 'recent',
      label: t('statistics.official.reportRecentPlay'),
      value: report.recentPlay.subtitle,
    });
  }
  if (report.listenProfile) {
    tiles.push({
      key: 'archive',
      label: t('statistics.official.reportListenProfile'),
      value: report.listenProfile.subtitle || report.listenProfile.title,
    });
  }

  const trackGroups = overview
    ? [
        { key: 'day', label: t('statistics.official.reportDayTracks'), tracks: overview.dayTracks },
        {
          key: 'week',
          label: t('statistics.official.reportWeekTracks'),
          tracks: overview.weekTracks,
        },
        {
          key: 'month',
          label: t('statistics.official.reportMonthTracks'),
          tracks: overview.monthTracks,
        },
        {
          key: 'year',
          label: t('statistics.official.reportYearTracks'),
          tracks: overview.yearTracks,
        },
      ].filter((group) => group.tracks.length > 0)
    : [];
  const reportCard = overview?.card && overview.card.tracks.length > 0 ? overview.card : null;

  return (
    <section
      className="official-statistics__panel official-statistics__report"
      aria-labelledby="official-listening-report-title"
    >
      <header className="official-statistics__panel-head">
        <div>
          <h2 id="official-listening-report-title">{t('statistics.official.report')}</h2>
          <p>{t('statistics.official.reportDescription')}</p>
        </div>
      </header>

      <div className="official-statistics__report-identity">
        <AccountAvatar
          className="official-statistics__report-avatar"
          identity={{ avatarUrl: report.user.avatar || null, label: report.user.nick, initial }}
        />
        <div className="official-statistics__report-identity-copy">
          <strong>{report.user.nick}</strong>
          <span>
            {report.user.personaName && <em>{report.user.personaName}</em>}
            {t('statistics.official.reportStreak', {
              consecutive: report.consecutiveDays,
              total: report.totalDays,
            })}
          </span>
        </div>
        {report.reportDate && (
          <small>{t('statistics.official.reportDate', { date: report.reportDate })}</small>
        )}
      </div>

      {tiles.length > 0 && (
        <div className="official-statistics__report-tiles">
          {tiles.map((tile) => (
            <article className="official-statistics__report-tile" key={tile.key}>
              <span>{tile.label}</span>
              <strong>{tile.value}</strong>
              {tile.meta && <small>{tile.meta}</small>}
            </article>
          ))}
        </div>
      )}

      {overview?.listenTime && overview.listenTime.listenCnt > 0 && (
        <p className="official-statistics__report-summary">
          {t('statistics.official.reportListenSummary', {
            count: overview.listenTime.listenCnt,
            duration: formatTotalDuration(overview.listenTime.listenTimeSec * 1_000, i18n.language),
          })}
          {overview.listenTime.activeHour > 0 &&
            ` · ${t('statistics.official.reportActiveHour', {
              hour: overview.listenTime.activeHour,
            })}`}
        </p>
      )}

      {(report.listenTime?.durationChart.length ?? 0) > 0 && (
        <div className="official-statistics__report-block">
          <h3>{t('statistics.official.reportListenTimeChart')}</h3>
          <ReportBarChart
            label={t('statistics.official.reportListenTimeChart')}
            points={(report.listenTime?.durationChart ?? []).map((point) => ({
              label: point.date,
              value: point.value,
            }))}
            formatValue={(value) => number.format(value)}
          />
        </div>
      )}

      {overview && overview.months.length > 0 && (
        <div className="official-statistics__report-block">
          <h3>{t('statistics.official.reportMonthlyChart')}</h3>
          <ReportBarChart
            label={t('statistics.official.reportMonthlyChart')}
            points={overview.months.map((entry) => ({
              label: t('statistics.official.monthLabel', {
                month: Number.parseInt(entry.month.slice(4), 10) || entry.month,
              }),
              value: entry.count,
            }))}
            formatValue={(value) => number.format(value)}
          />
        </div>
      )}

      {overview && overview.modules.length > 0 && (
        <div className="official-statistics__report-modules">
          {overview.modules.map((module, index) => (
            <ReportModule key={`${module.title}-${index}`} module={module} />
          ))}
        </div>
      )}

      {(reportCard || trackGroups.length > 0) && (
        <div className="official-statistics__report-tracks">
          {reportCard && (
            <button
              type="button"
              className="official-statistics__report-card"
              aria-label={t('statistics.official.reportOpenTracks', { title: reportCard.title })}
              onClick={() =>
                onOpenTracks({
                  title: reportCard.title,
                  subtitle: reportCard.subtitle,
                  cover: reportCard.cover,
                  tracks: reportCard.tracks,
                })
              }
            >
              <Artwork
                artwork={reportCard.cover}
                className="official-statistics__report-card-art"
                purpose="medium"
                fallback={<Music2 size={24} />}
              />
              <span>
                <strong>{reportCard.title}</strong>
                {reportCard.subtitle && <small>{reportCard.subtitle}</small>}
              </span>
            </button>
          )}
          {trackGroups.map((group) => (
            <button
              key={group.key}
              type="button"
              className="official-statistics__report-track-group"
              onClick={() => onOpenTracks({ title: group.label, tracks: group.tracks })}
            >
              <span>{group.label}</span>
              <strong>
                {t('statistics.official.reportTracksCount', { count: group.tracks.length })}
              </strong>
            </button>
          ))}
        </div>
      )}

      {scenes.length > 0 && (
        <div className="official-statistics__report-block">
          <h3>{t('statistics.official.reportMoments')}</h3>
          <div className="official-statistics__report-scenes">
            {scenes.map((scene, index) => (
              <article
                className="official-statistics__report-scene"
                key={`${scene.date}-${scene.title}-${index}`}
              >
                <Artwork
                  artwork={scene.cover}
                  className="official-statistics__report-scene-art"
                  purpose="medium"
                  fallback={<Music2 size={20} />}
                />
                <div>
                  <strong>{scene.title}</strong>
                  {(scene.subtitle || scene.timeRange) && (
                    <small>{[scene.subtitle, scene.timeRange].filter(Boolean).join(' · ')}</small>
                  )}
                  {scene.desc && <p>{scene.desc}</p>}
                  {scene.tag && <em>{scene.tag}</em>}
                </div>
              </article>
            ))}
          </div>
        </div>
      )}
    </section>
  );
}

function ReportModule({ module }: { module: AccountListeningReportModule }) {
  const { i18n } = useTranslation('pages');
  const number = useMemo(() => new Intl.NumberFormat(i18n.language), [i18n.language]);
  return (
    <article className="official-statistics__report-module">
      <span>{module.title}</span>
      <strong>
        {module.subtitle}
        {module.words && <small>{module.words}</small>}
      </strong>
      {module.chart.length > 0 && (
        <ReportBarChart
          label={module.title}
          points={module.chart}
          formatValue={(value) => number.format(Math.round(value * 10) / 10)}
        />
      )}
    </article>
  );
}

function ReportBarChart({
  points,
  formatValue,
  label,
}: {
  points: AccountListeningReportChartPoint[];
  formatValue: (value: number) => string;
  label: string;
}) {
  const max = Math.max(1, ...points.map((point) => Math.max(0, point.value)));
  return (
    <div className="official-statistics__report-chart" role="img" aria-label={label}>
      {points.map((point, index) => (
        <div className="official-statistics__report-chart-point" key={`${point.label}-${index}`}>
          <span>{formatValue(point.value)}</span>
          <div className="official-statistics__report-chart-track">
            <i
              style={{
                height: `${Math.max(5, (Math.max(0, point.value) / max) * 100)}%`,
              }}
            />
          </div>
          <small>{point.label}</small>
        </div>
      ))}
    </div>
  );
}

function AccountListeningReportTracksDialog({
  dialog,
  onClose,
}: {
  dialog: AccountListeningReportTracksDialog;
  onClose: () => void;
}) {
  const { t } = useTranslation('pages');
  const { t: common } = useTranslation('common');
  return (
    <PluginDialog label={dialog.title} closeLabel={common('close')} wide onClose={onClose}>
      <div className="official-statistics-detail">
        <header className="official-statistics-detail__header">
          {dialog.cover && (
            <Artwork
              artwork={dialog.cover}
              className="official-statistics-detail__art"
              purpose="medium"
              fallback={<Music2 size={24} />}
            />
          )}
          <div>
            <h2>{dialog.title}</h2>
            {dialog.subtitle && <p>{dialog.subtitle}</p>}
            <small>{t('statistics.official.trackCount', { count: dialog.tracks.length })}</small>
          </div>
        </header>
        {dialog.tracks.length > 0 ? (
          <TrackList tracks={dialog.tracks} showAlbum />
        ) : (
          <EmptyState size="inline" title={t('statistics.official.emptyTracks')} />
        )}
      </div>
    </PluginDialog>
  );
}
