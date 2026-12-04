import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import i18n from '../i18n';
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
  beforeEach(async () => {
    await i18n.changeLanguage('en-US');
    vi.mocked(pluginSettingsSet).mockClear();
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
    await waitFor(() => expect(screen.getByRole('switch', { name: 'Resume' })).toBeChecked());
    expect(screen.getByRole('region', { name: 'Configuration' })).toBeVisible();
    expect(container.querySelector('.plugin-settings__field, details')).toBeNull();
  });

  it('switches translated rules and accessible actions without rewriting settings', async () => {
    render(
      <PluginSettingsForm
        pluginId="dev.test"
        schema={{
          ...schema,
          groups: [{ ...schema.groups[0], description: 'Shared rules' }, schema.groups[1]],
          fields: [
            { ...schema.fields[0], description: 'Pick a transition' },
            ...schema.fields.slice(1),
          ],
          i18n: {
            zh: { Global: '全局', Fade: '淡入', None: '无' },
            'zh-CN': {
              Preset: '预设',
              Menus: '菜单',
              'Shared rules': '共享规则',
              'Pick a transition': '选择过渡效果',
            },
            'zh-TW': { Global: '全域', Preset: '預設', Menus: '選單', None: '無' },
          },
        }}
      />,
    );
    await screen.findByText('Inherited: Fade from Global › Preset');
    await act(async () => {
      await i18n.changeLanguage('zh-CN');
    });
    expect(screen.getByText('共享规则')).toBeVisible();
    expect(screen.getByRole('combobox', { name: '预设' })).toHaveAccessibleDescription(
      '选择过渡效果',
    );
    expect(screen.getByText('继承：淡入，来自 全局 › 预设')).toBeVisible();
    expect(screen.getByRole('button', { name: '重播 全局 › 预设 的预览' })).toBeVisible();
    expect(screen.getByLabelText('将 Lyrics › Close 重置为继承')).toBeInTheDocument();
    await act(async () => {
      await i18n.changeLanguage('zh-TW');
    });
    expect(screen.getByText('Shared rules')).toBeVisible();
    expect(screen.getByText('全域')).toBeVisible();
    const menus = screen.getByRole('combobox', { name: '選單' });
    expect(within(menus).getByRole('option', { name: '淡入' })).toHaveValue('fade');
    expect(within(menus).getByRole('option', { name: '無' })).toHaveValue('none');
    expect(pluginSettingsSet).not.toHaveBeenCalled();
    fireEvent.change(menus, { target: { value: 'none' } });
    await waitFor(() =>
      expect(pluginSettingsSet).toHaveBeenCalledWith('dev.test', { menu: 'none' }),
    );
    await act(async () => {
      await i18n.changeLanguage('en-US');
    });
    expect(screen.getByLabelText('Menus')).toHaveValue('none');
  });

  it('keeps plain and multiselect translations local to their plugin', async () => {
    await i18n.changeLanguage('zh-CN');
    const fields = [
      {
        id: 'mode',
        type: 'select',
        label: 'Mode',
        description: 'Pick one',
        options: ['soft', { value: 'hard', label: 'Hard' }],
      },
      { id: 'modes', type: 'multiselect', label: 'Modes', options: ['soft'] },
    ];
    render(
      <PluginSettingsForm
        pluginId="dev.local"
        schema={{
          fields,
          i18n: {
            'zh-CN': {
              Mode: '模式',
              Modes: '多个模式',
              'Pick one': '选择一项',
              soft: '柔和',
              Hard: 42,
            },
          },
        }}
      />,
    );
    render(<PluginSettingsForm pluginId="dev.legacy" schema={{ fields }} />);
    const select = screen.getByRole('combobox', { name: '模式' });
    expect(select).toHaveAccessibleDescription('选择一项');
    expect(within(select).getByRole('option', { name: '柔和' })).toHaveValue('soft');
    expect(within(select).getByRole('option', { name: 'Hard' })).toHaveValue('hard');
    expect(screen.getByRole('combobox', { name: 'Mode' })).toHaveAccessibleDescription('Pick one');
    const choice = within(screen.getByRole('group', { name: '多个模式' })).getByLabelText('柔和');
    await waitFor(() => expect(choice).toBeEnabled());
    fireEvent.click(choice);
    await waitFor(() =>
      expect(pluginSettingsSet).toHaveBeenCalledWith('dev.local', { modes: ['soft'] }),
    );
  });
});
