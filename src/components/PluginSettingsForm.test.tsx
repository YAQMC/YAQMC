import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../i18n';
import { pluginSettingsGet, pluginSettingsSet } from '../application/plugin-runtime';
import { PluginSettingsForm } from './PluginSettingsForm';

vi.mock('../application/yaqmc-runtime', () => ({
  getYaqmcClient: () => ({ invoke: vi.fn(async () => undefined) }),
}));
vi.mock('../application/plugin-runtime', () => ({
  pluginSettingsGet: vi.fn(),
  pluginSettingsSet: vi.fn(),
  pluginSettingVariables: (_id: string, values: Record<string, unknown>) =>
    Object.fromEntries(
      Object.entries(values).map(([key, value]) => [`--t--${key}`, String(value)]),
    ),
}));

const options = [
  { value: 'fade', label: 'Fade' },
  { value: 'none', label: 'None' },
];
const schema = {
  groups: [
    { id: 'global', label: 'Global' },
    { id: 'lyrics', label: 'Lyrics', collapsed: true },
  ],
  fields: [
    {
      id: 'all',
      type: 'select',
      group: 'global',
      label: 'Preset',
      default: 'fade',
      options,
      preview: true,
    },
    { id: 'menu', type: 'select', group: 'global', label: 'Menus', inherits: ['all'], options },
    {
      id: 'lyrics-back',
      type: 'select',
      group: 'lyrics',
      label: 'Close',
      inherits: ['menu', 'all'],
      options,
    },
    {
      id: 'lyrics-back-ms',
      type: 'number',
      group: 'lyrics',
      label: 'Close ms',
      inherits: [],
      min: 0,
      max: 2000,
    },
  ],
};

describe('PluginSettingsForm', () => {
  beforeEach(() => {
    vi.mocked(pluginSettingsGet).mockResolvedValue({ all: 'fade', 'lyrics-back': 'none' });
    vi.mocked(pluginSettingsSet).mockImplementation(async (_id, patch) => ({
      all: 'fade',
      ...Object.fromEntries(Object.entries(patch).filter(([, value]) => value !== null)),
    }));
  });

  it('shows where each value comes from and resets an override to inherit', async () => {
    render(<PluginSettingsForm pluginId="dev.test" schema={schema} />);
    expect(await screen.findByText('Inherited: Fade from Global › Preset')).toBeTruthy();
    expect(screen.getByText('Overrides: 1')).toBeTruthy();
    const close = screen.getByLabelText('Close') as HTMLSelectElement;
    expect(close.value).toBe('none');
    expect(screen.getByText('Set here; overrides inherited rules')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Reset Lyrics › Close to inherit' }));
    await waitFor(() =>
      expect(pluginSettingsSet).toHaveBeenCalledWith('dev.test', { 'lyrics-back': null }),
    );
    await waitFor(() => expect(close.value).toBe(''));

    fireEvent.change(screen.getByLabelText('Menus'), { target: { value: 'none' } });
    await waitFor(() =>
      expect(pluginSettingsSet).toHaveBeenCalledWith('dev.test', { menu: 'none' }),
    );
    // The chain is ordered: a set interaction rule beats the global default after it.
    expect(await screen.findByText('Inherited: None from Global › Menus')).toBeTruthy();
    fireEvent.change(screen.getByLabelText('Close ms'), { target: { value: '' } });
    expect(pluginSettingsSet).not.toHaveBeenCalledWith('dev.test', { 'lyrics-back-ms': 0 });
  });

  it('replays the preview sample with the effective value and setting variables', async () => {
    const { container } = render(<PluginSettingsForm pluginId="dev.test" schema={schema} />);
    await screen.findByText('Inherited: Fade from Global › Preset');
    const preview = () =>
      container.querySelector('[data-yaqmc-setting-preview="all"]') as HTMLElement;
    const first = preview();
    expect(first.dataset.value).toBe('fade');
    expect(first.style.getPropertyValue('--t--lyrics-back')).toBe('none');
    fireEvent.click(screen.getByRole('button', { name: 'Replay preview of Global › Preset' }));
    expect(preview()).not.toBe(first);
  });

  it('keeps the plain form for schemas without groups or inheritance', async () => {
    vi.mocked(pluginSettingsGet).mockResolvedValue({ resume: true });
    const { container } = render(
      <PluginSettingsForm
        pluginId="dev.plain"
        schema={{ fields: [{ id: 'resume', type: 'boolean', label: 'Resume' }] }}
      />,
    );
    await waitFor(() =>
      expect((screen.getByLabelText('Resume') as HTMLInputElement).checked).toBe(true),
    );
    expect(container.querySelector('label.settings-row')).toBeTruthy();
    expect(container.querySelector('.plugin-settings__field, details')).toBeNull();
  });
});
