import {
  Heart,
  AudioLines,
  ListMusic,
  Mic2,
  Pause,
  Play,
  Puzzle,
  SkipBack,
  SkipForward,
  Volume1,
  Volume2,
  VolumeX,
} from 'lucide-react';
import {
  useContext,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
} from 'react';
import type { TFunction } from 'i18next';
import { useAccountStore, useFavoriteState } from '../application/account-runtime';
import {
  getEstimatedPositionMs,
  useCurrentSong,
  usePlayerStore,
  type PlaybackFailure,
} from '../application/player-store';
import { ProviderContext } from '../application/provider-context';
import { isAccountMusicProvider } from '../providers/music-provider';
import { formatDuration } from '../utils/format';
import { Artwork } from './ui/Artwork';
import { TrackAccessBadge } from './TrackAccessBadge';
import { IconButton } from './ui/IconButton';
import { CommentsButton } from './CommentsPanel';
import { useCommentsPanelStore } from '../application/comments-panel-store';
import { Select, type SelectOption } from './ui/Select';
import { PlaybackModeControl } from './PlaybackModeControl';
import { useTranslation } from 'react-i18next';
import { dispatchPluginUiAction } from '../application/plugin-runtime';
import { usePluginUiSnapshot } from '../application/plugin-ui';
import { isAndroidRuntime, supportsLyricsSurfaces } from '../application/host-capabilities';
import { isNativeRuntime } from '../application/native-player-runtime';
import { usePreferencesStore } from '../application/preferences';
import { useLyricsStore } from '../application/lyrics-store';
import { selectLyricCursor } from '../application/lyrics-timing';
import type { AudioQuality, AudioQualityPreference, QualityCapabilityState } from '../domain/music';
import { EntityLink } from './EntityLink';
import { ActionMenu, ActionMenuItem } from './ui/ActionMenu';
import { SongShareMenuItems } from './SongShareActions';
import { PluginSongBadges } from './PluginSongBadges';
import { useCompactPlayerLayout } from '../application/use-compact-player-layout';
import { DevicePlaybackControl } from './DevicePlaybackControl';

function VolumeIcon({ muted, volume }: { muted: boolean; volume: number }) {
  if (muted || volume === 0) return <VolumeX size={17} />;
  if (volume < 0.5) return <Volume1 size={17} />;
  return <Volume2 size={17} />;
}

const rangeKeys = new Set([
  'ArrowLeft',
  'ArrowRight',
  'ArrowUp',
  'ArrowDown',
  'Home',
  'End',
  'PageUp',
  'PageDown',
]);

const arrowSeekStepMs = 5_000;

function PlayerProgressSlider({
  current,
  t,
}: {
  current: ReturnType<typeof useCurrentSong>;
  t: TFunction<'player'>;
}) {
  const isPlaying = usePlayerStore((state) => state.isPlaying);
  const isScrubbing = usePlayerStore((state) => state.isScrubbing);
  const playbackDurationMs = usePlayerStore((state) => state.playbackDurationMs);
  const pausedPositionMs = usePlayerStore((state) => (state.isPlaying ? null : state.positionMs));
  const beginScrub = usePlayerStore((state) => state.beginScrub);
  const previewScrub = usePlayerStore((state) => state.previewScrub);
  const commitScrub = usePlayerStore((state) => state.commitScrub);
  const interaction = useRef<string | number | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const timeRef = useRef<HTMLSpanElement>(null);
  const [draft, setDraft] = useState<number | null>(null);
  const [hoverMs, setHoverMs] = useState<number | null>(null);
  const lyrics = useLyricsStore((state) => (state.songId === current?.id ? state.document : null));
  const offset = usePreferencesStore((state) => state.lyrics.timingOffsetMs);
  const snap = usePreferencesStore((state) => state.lyrics.snapSeek);
  const preview = draft ?? hoverMs;
  const line = preview === null ? null : selectLyricCursor(lyrics, preview + offset).line;
  const [visualMs, setVisualMs] = useState(() => getEstimatedPositionMs());
  const duration = playbackDurationMs ?? current?.durationMs ?? 0;
  const displayPosition = draft ?? visualMs;
  const progress = duration === 0 ? 0 : (displayPosition / duration) * 100;

  useEffect(() => {
    if (pausedPositionMs === null) return;
    if (interaction.current === null) setVisualMs(pausedPositionMs);
  }, [pausedPositionMs]);

  useEffect(() => {
    if (!isPlaying || isScrubbing) return;
    let frame = 0;
    let lastLabel = '';
    let lastCommit = 0;
    const tick = (now: number) => {
      if (interaction.current === null) {
        const ms = getEstimatedPositionMs();
        const node = inputRef.current;
        if (node && document.documentElement.dataset.compositorProbe !== 'no-progress-raf') {
          node.value = String(ms);
          const max = Number(node.max) || 1;
          node.style.setProperty('--range-progress', `${(ms / max) * 100}%`);
        }
        const label = formatDuration(ms);
        if (timeRef.current && label !== lastLabel) {
          timeRef.current.textContent = label;
          lastLabel = label;
        }
        if (now - lastCommit >= 250) {
          lastCommit = now;
          setVisualMs(ms);
        }
      }
      frame = window.requestAnimationFrame(tick);
    };
    frame = window.requestAnimationFrame(tick);
    return () => window.cancelAnimationFrame(frame);
  }, [isPlaying, isScrubbing]);

  const capture = (event: ReactPointerEvent<HTMLInputElement>) => {
    if (interaction.current !== null || event.button !== 0) return;
    interaction.current = event.pointerId;
    try {
      event.currentTarget.setPointerCapture(event.pointerId);
    } catch {
      // Synthetic Playwright/jsdom pointer events may not be capturable.
    }
    beginScrub();
    setDraft(Number(event.currentTarget.value));
  };
  const release = (
    event: ReactPointerEvent<HTMLInputElement> | ReactKeyboardEvent<HTMLInputElement>,
  ) => {
    const pointer = !('key' in event);
    if (interaction.current !== (pointer ? event.pointerId : event.key)) return;
    interaction.current = null;
    let next = Number(event.currentTarget.value);
    if (snap && lyrics && lyrics.syncMode !== 'unsynchronized' && pointer) {
      const nearest = lyrics.lines.reduce<number | null>((best, candidate) => {
        if (candidate.startMs === null) return best;
        const start = candidate.startMs + lyrics.metadata.offsetMs - offset;
        return Math.abs(start - next) <= 450 &&
          (best === null || Math.abs(start - next) < Math.abs(best - next))
          ? start
          : best;
      }, null);
      if (nearest !== null) next = Math.max(0, Math.min(duration, nearest));
    }
    setDraft(null);
    setHoverMs(null);
    setVisualMs(next);
    commitScrub(next);
  };
  const cancel = () => {
    setHoverMs(null);
    if (interaction.current === null) return;
    interaction.current = null;
    usePlayerStore.getState().cancelScrub();
    setDraft(null);
    setVisualMs(getEstimatedPositionMs());
  };
  const cancelPointer = (event: ReactPointerEvent<HTMLInputElement>) => {
    if (interaction.current === event.pointerId) cancel();
  };
  useEffect(
    () => () => {
      if (interaction.current !== null) usePlayerStore.getState().cancelScrub();
    },
    [],
  );

  return (
    <div className="player-progress">
      <span ref={timeRef}>{formatDuration(displayPosition)}</span>
      <input
        ref={inputRef}
        type="range"
        min={0}
        max={Math.max(duration, 1)}
        step={1}
        value={displayPosition}
        onPointerDown={capture}
        onPointerMove={(event) => {
          if (interaction.current !== null || event.pointerType === 'touch') return;
          const rect = event.currentTarget.getBoundingClientRect();
          if (rect.width > 0)
            setHoverMs(
              duration * Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width)),
            );
        }}
        onPointerLeave={() => setHoverMs(null)}
        onPointerUp={release}
        onPointerCancel={cancelPointer}
        onLostPointerCapture={cancelPointer}
        onBlur={cancel}
        onKeyDown={(event) => {
          if (!rangeKeys.has(event.key) || event.altKey || event.ctrlKey || event.metaKey) return;
          if (interaction.current !== null && interaction.current !== event.key) {
            event.preventDefault();
            return;
          }
          if (interaction.current === null) {
            interaction.current = event.key;
            beginScrub();
          }
          let next = Number(event.currentTarget.value);
          if (event.key.startsWith('Arrow')) {
            event.preventDefault();
            const forward = event.key === 'ArrowRight' || event.key === 'ArrowUp';
            next = Math.max(
              0,
              Math.min(duration, next + (forward ? arrowSeekStepMs : -arrowSeekStepMs)),
            );
            previewScrub(next);
          }
          setDraft(next);
        }}
        onKeyUp={release}
        onChange={(event) => {
          if (interaction.current === null) return;
          const next = Number(event.target.value);
          setDraft(next);
          previewScrub(next);
        }}
        onInput={(event) => {
          if (interaction.current === null) return;
          const next = Number(event.currentTarget.value);
          setDraft(next);
          previewScrub(next);
        }}
        disabled={!current}
        aria-label={t('position')}
        style={{ '--range-progress': `${progress}%` } as CSSProperties}
      />
      <span>{formatDuration(duration)}</span>
      {preview !== null && current && (
        <output className="seek-lyric-preview">
          {formatDuration(preview)}
          {line?.text ? ` · ${line.text}` : ''}
        </output>
      )}
    </div>
  );
}

function PlayerVolumeSlider({ t }: { t: TFunction<'player'> }) {
  const volume = usePlayerStore((state) => state.volume);
  const isMuted = usePlayerStore((state) => state.isMuted);
  const beginVolumeScrub = usePlayerStore((state) => state.beginVolumeScrub);
  const setVolume = usePlayerStore((state) => state.setVolume);
  const toggleMuted = usePlayerStore((state) => state.toggleMuted);
  const dragging = useRef(false);
  const [draft, setDraft] = useState<number | null>(null);
  const shown = draft ?? (isMuted ? 0 : volume);
  const volumeProgress = shown * 100;

  const capture = (event: ReactPointerEvent<HTMLInputElement>) => {
    dragging.current = true;
    try {
      event.currentTarget.setPointerCapture(event.pointerId);
    } catch {
      // Synthetic Playwright/jsdom pointer events may not be capturable.
    }
    beginVolumeScrub();
    setDraft(Number(event.currentTarget.value));
  };
  const release = (
    event: ReactPointerEvent<HTMLInputElement> | ReactKeyboardEvent<HTMLInputElement>,
  ) => {
    dragging.current = false;
    const next = Number(event.currentTarget.value);
    setDraft(null);
    setVolume(next);
  };

  return (
    <div className="volume-control yaqmc-no-drag">
      <IconButton label={isMuted ? t('unmute') : t('mute')} size="small" onClick={toggleMuted}>
        <VolumeIcon muted={isMuted} volume={shown} />
      </IconButton>
      <input
        type="range"
        className="yaqmc-no-drag"
        min={0}
        max={1}
        step={0.01}
        value={shown}
        onPointerDown={capture}
        onPointerUp={release}
        onPointerCancel={release}
        onKeyDown={(event) => {
          dragging.current = true;
          beginVolumeScrub();
          setDraft(Number(event.currentTarget.value));
        }}
        onKeyUp={release}
        onChange={(event) => {
          if (!dragging.current) return;
          const next = Number(event.target.value);
          setDraft(next);
          setVolume(next);
        }}
        onInput={(event) => {
          if (!dragging.current) return;
          const next = Number(event.currentTarget.value);
          setDraft(next);
          setVolume(next);
        }}
        aria-label={t('volume')}
        style={{ '--range-progress': `${volumeProgress}%` } as CSSProperties}
      />
    </div>
  );
}

interface PlayerBarProps {
  inert?: boolean;
  onToggleQueue?: () => void;
}

export function PlayerBar({ onToggleQueue, inert }: PlayerBarProps) {
  const { t: comments } = useTranslation('lyrics', { keyPrefix: 'comments' });
  const { t } = useTranslation('player');
  const { t: common } = useTranslation('common');
  const pluginBar = usePluginUiSnapshot().playerBar;
  const current = useCurrentSong();
  const compact = useCompactPlayerLayout();
  const provider = useContext(ProviderContext);
  const accountProvider = provider && isAccountMusicProvider(provider) ? provider : null;
  const accountSnapshot = useAccountStore((state) => state.snapshot);
  const setFavorite = useAccountStore((state) => state.setFavorite);
  const { favorite, pending: favoritePending } = useFavoriteState(
    current?.id,
    current?.isFavorite ?? false,
  );
  const isPlaying = usePlayerStore((state) => state.isPlaying);
  const playbackState = usePlayerStore((state) => state.playbackState);
  const playbackError = usePlayerStore((state) => state.playbackError);
  const sourceSelection = usePlayerStore((state) => state.sourceSelection);
  const queueOpen = usePlayerStore((state) => state.queueOpen);
  const togglePlayback = usePlayerStore((state) => state.togglePlayback);
  const next = usePlayerStore((state) => state.next);
  const previous = usePlayerStore((state) => state.previous);
  const setQuality = usePlayerStore((state) => state.setQuality);
  const toggleQueue = usePlayerStore((state) => state.toggleQueue);
  const openLyrics = usePlayerStore((state) => state.openLyrics);
  const desktopEnabled = usePreferencesStore((state) => state.surfaces.desktop.enabled);
  const updateSurface = usePreferencesStore((state) => state.updateSurface);
  const playbackStatus = playbackLabel(playbackState, playbackError, t);
  const favoriteLabel = current
    ? favoritePending
      ? t('favoritePending', { title: current.title })
      : favorite
        ? t('removeFavorite', { title: current.title })
        : t('addFavorite', { title: current.title })
    : t('favorite');
  const hasWritableProviderReference =
    current?.provider?.providerId === accountProvider?.id &&
    Boolean(current?.provider?.trackId.trim());
  const favoriteAvailable =
    current !== undefined &&
    accountProvider !== null &&
    (accountSnapshot.state !== 'authenticated' ||
      (accountSnapshot.capabilities.favoriteWrite && hasWritableProviderReference));
  const selectedQuality = sourceSelection?.requestedQuality ?? 'automatic';
  const qualityAvailable = Boolean(current?.provider?.trackId.trim());
  const capabilityByQuality = new Map(
    sourceSelection?.qualityCapabilities?.map((capability) => [capability.quality, capability]),
  );
  const qualityOption = (
    quality: AudioQuality,
    label: string,
  ): SelectOption<AudioQualityPreference> => {
    const capability = capabilityByQuality.get(quality);
    const catalogMissing =
      current?.unavailableQualities?.includes(quality) &&
      (!capability || capability.resource === 'unknown') &&
      (sourceSelection?.preview !== false || sourceSelection.resolvedQuality !== quality);
    return {
      value: quality,
      label,
      description: capability
        ? qualityCapabilityLabel(
            catalogMissing ? { ...capability, resource: 'unavailable' } : capability,
            t,
          )
        : catalogMissing
          ? t('qualityTrackUnavailable')
          : undefined,
      disabled:
        Boolean(catalogMissing) ||
        (capability !== undefined && qualityCapabilityDefinitelyUnavailable(capability)),
    };
  };
  const qualityOptions: readonly SelectOption<AudioQualityPreference>[] = [
    {
      value: 'automatic',
      label: t('qualityAutomatic'),
      description: sourceSelection
        ? t('qualityAutomaticResolved', {
            quality: qualityLabel(sourceSelection.resolvedQuality, t),
          })
        : undefined,
    },
    qualityOption('standard', t('qualityStandard')),
    qualityOption('high', t('qualityHigh')),
    qualityOption('lossless', t('qualityLossless')),
    qualityOption('hi-res', t('qualityHiRes')),
    qualityOption('master', t('qualityMaster')),
  ];

  return (
    <footer className="player-bar" aria-label={t('region')} data-yaqmc="player-bar" inert={inert}>
      <div className="player-bar__track">
        {current ? (
          <>
            <button
              type="button"
              className="player-bar__artwork-button"
              aria-label={t('openLyrics')}
              onClick={openLyrics}
            >
              <Artwork
                artwork={current.artwork}
                provider={current.provider}
                className="player-bar__artwork"
                loading="eager"
                purpose="small"
              />
            </button>
            <div className="player-bar__track-copy">
              <EntityLink
                entity="song"
                id={current.id}
                className="player-bar__title-link"
                ariaLabel={current.title}
                dataYaqmc="track-title"
              >
                {current.title}
              </EntityLink>
              <span className="player-bar__artist-links">
                <PluginSongBadges song={current} />
                {current.artists.map((artist, artistIndex) => (
                  <span key={`${artist.id}-${artistIndex}`}>
                    {artistIndex > 0 && ', '}
                    <EntityLink
                      entity="artist"
                      id={artist.id}
                      className="player-bar__artist-link"
                      ariaLabel={artist.name}
                    >
                      {artist.name}
                    </EntityLink>
                  </span>
                ))}
              </span>
              <TrackAccessBadge song={current} />
              {playbackState !== 'playing' && playbackState !== 'paused' && (
                <small
                  role="status"
                  data-state={playbackState}
                  data-error-code={playbackError?.code}
                  title={playbackStatus || undefined}
                >
                  {playbackStatus}
                </small>
              )}
              {sourceSelection?.fallbackReason && (
                <small
                  className="player-bar__fallback"
                  data-fallback-reason={sourceSelection.fallbackReason}
                >
                  {playbackFallbackLabel(sourceSelection.fallbackReason, t)}
                </small>
              )}
            </div>
            {!compact && (
              <IconButton
                label={favoriteLabel}
                size="small"
                active={favorite}
                disabled={!favoriteAvailable || favoritePending}
                onClick={() => {
                  if (accountProvider) void setFavorite(accountProvider, current, !favorite);
                }}
              >
                <Heart size={15} fill={favorite ? 'currentColor' : 'none'} />
              </IconButton>
            )}
            <ActionMenu
              label={t('moreActions', { title: current.title })}
              size="small"
              className="player-bar__more"
            >
              {compact && (
                <ActionMenuItem
                  disabled={!favoriteAvailable || favoritePending}
                  onClick={() => {
                    if (accountProvider) return setFavorite(accountProvider, current, !favorite);
                  }}
                >
                  {favoriteLabel}
                </ActionMenuItem>
              )}
              {compact && (
                <ActionMenuItem onClick={() => useCommentsPanelStore.getState().open(current)}>
                  {comments('open')}
                </ActionMenuItem>
              )}
              {compact && (
                <ActionMenuItem onClick={onToggleQueue ?? toggleQueue}>
                  {t('showQueue')}
                </ActionMenuItem>
              )}
              {compact &&
                qualityOptions.map((option) => (
                  <ActionMenuItem
                    key={option.value}
                    disabled={!qualityAvailable || Boolean(option.disabled)}
                    onClick={() => setQuality(option.value)}
                  >
                    {selectedQuality === option.value ? '✓ ' : ''}
                    {t('qualityMenu')}: {option.label}
                  </ActionMenuItem>
                ))}
              <SongShareMenuItems song={current} />
            </ActionMenu>
          </>
        ) : (
          <div className="player-bar__empty">{t('choose')}</div>
        )}
      </div>

      <div className="player-bar__center">
        <div className="player-controls">
          <DevicePlaybackControl />
          <PlaybackModeControl />
          <IconButton label={t('previous')} size="small" onClick={previous} disabled={!current}>
            <SkipBack size={17} fill="currentColor" />
          </IconButton>
          <button
            type="button"
            className="player-controls__play"
            onClick={togglePlayback}
            disabled={!current}
            aria-label={isPlaying ? common('pause') : common('play')}
          >
            {isPlaying ? (
              <Pause size={19} fill="currentColor" />
            ) : (
              <Play size={19} fill="currentColor" />
            )}
          </button>
          <IconButton label={t('next')} size="small" onClick={next} disabled={!current}>
            <SkipForward size={17} fill="currentColor" />
          </IconButton>
        </div>
        <PlayerProgressSlider current={current} t={t} />
      </div>

      <div className="player-bar__tools">
        <CommentsButton song={current} />
        <Select
          value={selectedQuality}
          options={qualityOptions}
          onChange={setQuality}
          ariaLabel={t('qualityMenu')}
          icon={AudioLines}
          className="player-quality-select"
          disabled={!qualityAvailable}
        />
        {!isAndroidRuntime() && supportsLyricsSurfaces() && (
          <IconButton
            label={desktopEnabled ? t('disableDesktopLyrics') : t('enableDesktopLyrics')}
            size="small"
            active={desktopEnabled}
            disabled={!isNativeRuntime || !supportsLyricsSurfaces()}
            onClick={() => updateSurface('desktop', { enabled: !desktopEnabled })}
          >
            <Mic2 size={16} />
          </IconButton>
        )}
        <IconButton
          label={t('showQueue')}
          size="small"
          active={queueOpen}
          onClick={onToggleQueue ?? toggleQueue}
        >
          <ListMusic size={16} />
        </IconButton>
        {pluginBar.map((action) => (
          <IconButton
            key={`${action.pluginId}:${action.id}`}
            label={`${action.pluginName}: ${action.label}`}
            size="small"
            onClick={() => dispatchPluginUiAction(action.pluginId, action.id, 'playerBar')}
          >
            <Puzzle size={16} />
          </IconButton>
        ))}
        <PlayerVolumeSlider t={t} />
      </div>
    </footer>
  );
}

function playbackLabel(
  state: string,
  error: PlaybackFailure | null,
  t: TFunction<'player'>,
): string {
  if (state === 'loading') return t('resolving');
  if (state === 'buffering') return t('preparing');
  if (state === 'ended') return t('ended');
  if (state === 'stopped') return t('stopped');
  if (state.endsWith('error')) return playbackErrorLabel(error?.code, t);
  return state === 'idle' ? '' : t('unavailable');
}

type PlaybackErrorKey =
  | 'errorTrackUnavailable'
  | 'errorSourceUnconfirmed'
  | 'errorMembership'
  | 'errorPurchase'
  | 'errorCopyright'
  | 'errorPluginUnsupported'
  | 'errorPluginUnavailable'
  | 'errorPluginFailure'
  | 'errorNetwork'
  | 'errorOutput'
  | 'errorDecoder'
  | 'errorEntitlement'
  | 'errorEntitlementUnknown'
  | 'errorDecryption'
  | 'errorSession'
  | 'errorSeek'
  | 'errorCache';

const playbackErrorKeys: Readonly<Record<string, PlaybackErrorKey>> = {
  'media-url-unavailable': 'errorSourceUnconfirmed',
  'track-unavailable': 'errorTrackUnavailable',
  'membership-required': 'errorMembership',
  'purchase-required': 'errorPurchase',
  'copyright-restricted': 'errorCopyright',
  'provider-playback-unsupported': 'errorPluginUnsupported',
  'provider-unavailable': 'errorPluginUnavailable',
  'provider-playback-failed': 'errorPluginFailure',
  'media-url-expired': 'errorNetwork',
  'network-failure': 'errorNetwork',
  'output-device-unavailable': 'errorOutput',
  'audio-engine-unavailable': 'errorOutput',
  'media-open-failed': 'errorDecoder',
  'decoder-unsupported': 'errorDecoder',
  'entitlement-insufficient': 'errorEntitlement',
  'entitlement-unknown': 'errorEntitlementUnknown',
  'media-decryption-failed': 'errorDecryption',
  'authentication-expired': 'errorSession',
  'http-range-unsupported': 'errorSeek',
  'seek-unsupported': 'errorSeek',
  'media-too-large': 'errorCache',
  'media-cache-failure': 'errorCache',
};

function playbackErrorLabel(code: string | undefined, t: TFunction<'player'>): string {
  const key = code ? playbackErrorKeys[code] : undefined;
  return key ? t(key) : t('unavailable');
}

function playbackFallbackLabel(
  reason:
    | 'source-unavailable'
    | 'account-rights'
    | 'entitlement-unknown'
    | 'client-unsupported'
    | 'preview-only',
  t: TFunction<'player'>,
): string {
  if (reason === 'account-rights') return t('fallbackAccountRights');
  if (reason === 'entitlement-unknown') return t('fallbackEntitlementUnknown');
  if (reason === 'client-unsupported') return t('fallbackClientUnsupported');
  if (reason === 'preview-only') return t('fallbackPreviewOnly');
  return t('fallbackSourceUnavailable');
}

function qualityCapabilityLabel(
  capability: QualityCapabilityState,
  t: TFunction<'player'>,
): string {
  return t('qualityCapabilitySummary', {
    entitlement: t(`qualityEntitlement.${capability.entitlement}`),
    resource: t(`qualityResource.${capability.resource}`),
    client: t(`qualityClient.${capability.client}`),
  });
}

function qualityCapabilityDefinitelyUnavailable(capability: QualityCapabilityState): boolean {
  return (
    capability.entitlement === 'denied' ||
    capability.resource === 'unavailable' ||
    capability.client === 'unsupported'
  );
}

function qualityLabel(quality: AudioQuality, t: TFunction<'player'>): string {
  if (quality === 'standard') return t('qualityStandard');
  if (quality === 'high') return t('qualityHigh');
  if (quality === 'lossless') return t('qualityLossless');
  if (quality === 'hi-res') return t('qualityHiRes');
  return t('qualityMaster');
}
