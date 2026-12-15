import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.hoisted(() => vi.fn());

vi.mock('./yaqmc-runtime', () => ({
  getYaqmcClient: () => ({ invoke }),
}));

import { usePlayReportSetting } from './play-report-setting';

function status(enabled: boolean) {
  return {
    enabled,
    platform: 'desktop' as const,
    reportStatus: 'not-sent' as const,
    lastErrorCode: null,
    lastReportedAtMs: null,
  };
}

describe('usePlayReportSetting', () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it('reads the per-profile switch and sends explicit changes', async () => {
    invoke.mockImplementation(async (_method: string, params: { enabled?: boolean }) =>
      status(params.enabled ?? false),
    );
    const hook = renderHook(() => usePlayReportSetting('qqmusic', 'work'));
    await waitFor(() => expect(hook.result.current.status?.enabled).toBe(false));
    expect(invoke).toHaveBeenCalledWith('provider_play_report', {
      providerId: 'qqmusic',
      profileId: 'work',
    });

    await act(async () => hook.result.current.configure(true));
    expect(invoke).toHaveBeenLastCalledWith('provider_play_report', {
      providerId: 'qqmusic',
      profileId: 'work',
      enabled: true,
    });
    expect(hook.result.current.status?.enabled).toBe(true);
  });

  it('does not call the core for other providers', async () => {
    const hook = renderHook(() => usePlayReportSetting('local', 'default'));
    expect(hook.result.current.supported).toBe(false);
    await act(async () => hook.result.current.configure(true));
    expect(invoke).not.toHaveBeenCalled();
  });
});
