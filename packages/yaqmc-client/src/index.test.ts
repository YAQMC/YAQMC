import { describe, expect, it } from 'vitest';
import {
  CORE_EVENT_CHANNELS,
  FRAME_HARD_CAP_BYTES,
  HOST_EVENT_CHANNELS,
  METHOD_NAMES,
  MIGRATED_METHOD_NAMES,
  PROTOCOL_ONLY_METHODS,
  PROTOCOL_VERSION,
  YaqmcClient,
} from './index';
import type { HostBridge } from './bridge';

function unusedBridge(): HostBridge {
  return {
    kind: 'fake',
    windowRole: 'main',
    window: {
      minimize: async () => undefined,
      toggleMaximize: async () => undefined,
      close: async () => undefined,
      setFullscreen: async () => undefined,
    },
    shell: {
      openExternal: async () => undefined,
    },
    invoke: async () => {
      throw new Error('unused');
    },
    listen: () => () => undefined,
  };
}

describe('@yaqmc/client protocol mirror', () => {
  it('exports protocol v1 and the 32 MiB hard cap', () => {
    expect(PROTOCOL_VERSION).toBe(1);
    expect(FRAME_HARD_CAP_BYTES).toBe(32 * 1024 * 1024);
  });

  it('mirrors 206 migrated methods plus 26 protocol-only methods', () => {
    expect(MIGRATED_METHOD_NAMES).toHaveLength(206);
    expect(MIGRATED_METHOD_NAMES).toContain('player_set_sleep_timer');
    expect(MIGRATED_METHOD_NAMES).toContain('player_get_sleep_timer');
    expect(MIGRATED_METHOD_NAMES).toContain('provider_comments_cancel');
    expect(MIGRATED_METHOD_NAMES).toContain('provider_create_comment');
    expect(MIGRATED_METHOD_NAMES).toContain('provider_set_comment_liked');
    expect(MIGRATED_METHOD_NAMES).toContain('provider_danmaku');
    expect(MIGRATED_METHOD_NAMES).toContain('provider_danmaku_cancel');
    expect(MIGRATED_METHOD_NAMES).toContain('provider_search_cancel');
    expect(MIGRATED_METHOD_NAMES).toContain('provider_device_playback_takeover');
    expect(MIGRATED_METHOD_NAMES).toContain('qqmusic_account_listening_statistics');
    expect(MIGRATED_METHOD_NAMES).toContain('qqmusic_account_listening_statistics_detail');
    expect(MIGRATED_METHOD_NAMES).toContain('qqmusic_auth_phone_security');
    expect(PROTOCOL_ONLY_METHODS).toHaveLength(26);
    expect(PROTOCOL_ONLY_METHODS).toContain('app_preferences_set_surface_enabled');
    expect(METHOD_NAMES).toHaveLength(232);
    expect(new Set(METHOD_NAMES).size).toBe(232);
  });

  it('mirrors ADR-004 core and host event channels', () => {
    expect([...CORE_EVENT_CHANNELS]).toEqual([
      'api://event',
      'player://snapshot',
      'lyrics://projection',
      'lyrics://document',
      'plugin://changed',
      'plugin://update-progress',
      'preferences://changed',
      'host://command',
      'host://provider-local-files',
      'core://log',
      'account://changed',
      'provider://profiles-changed',
    ]);
    expect([...HOST_EVENT_CHANNELS]).toEqual([
      'lyrics://surface-closed',
      'lyrics://surface-interaction',
      'app://open-settings',
      'app://open-catalog-song',
      'host://core-status',
      'host://update',
    ]);
  });

  it('constructs YaqmcClient over a HostBridge', () => {
    const bridge = unusedBridge();
    expect(new YaqmcClient(bridge).bridge).toBe(bridge);
  });
});
