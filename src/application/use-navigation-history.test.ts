import { act, renderHook, waitFor } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { useNavigationHistory } from './use-navigation-history';

describe('useNavigationHistory direction', () => {
  it('reports back for goBack and forward for navigate/goForward, ignoring no-op moves', async () => {
    const { result } = renderHook(() => useNavigationHistory('fake'));
    expect(result.current.direction).toBe('forward');
    act(() => result.current.goBack()); // nothing to go back to
    act(() => result.current.navigate({ page: 'settings' }));
    await waitFor(() => expect(result.current.route.page).toBe('settings'));
    act(() => result.current.goBack());
    await waitFor(() => expect(result.current.route.page).toBe('home'));
    expect(result.current.direction).toBe('back');
    act(() => result.current.goForward());
    await waitFor(() => expect(result.current.route.page).toBe('settings'));
    expect(result.current.direction).toBe('forward');
    act(() => result.current.goForward()); // already at the end: stays forward
    await waitFor(() => expect(result.current.direction).toBe('forward'));
  });
});
