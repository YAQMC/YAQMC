import type { TFunction } from 'i18next';
import type { HostCapabilities } from '@yaqmc/client';

export function matchesShortcut(title: string, query: string): boolean {
  const text = title.toLocaleLowerCase();
  const term = query.trim().toLocaleLowerCase();
  if (text.includes(term)) return true;
  if (!/^\p{Script=Han}+$/u.test(term)) return false;
  let cursor = 0;
  for (const char of term) {
    const at = text.indexOf(char, cursor);
    if (at < 0) return false;
    cursor = at + char.length;
  }
  return true;
}

const settingIds = [
  'general.language',
  'appearance.colorMode',
  'appearance.interfaceFontFamily',
  'appearance.interfaceFontScale',
  'appearance.palette',
  'appearance.background',
  'lyrics.chineseScript',
  'lyrics.translation',
  'lyrics.romanization',
  'lyrics.fontSize',
  'lyrics.fontWeight',
  'lyrics.timing',
  'lyrics.amllSpring',
  'lyrics.amllScale',
  'lyrics.amllBlur',
  'lyrics.amllHidePassedLines',
  'lyrics.amllWordFadeWidth',
  'lyrics.commentDanmaku',
  'lyrics.wordJump',
  'playback.quality',
  'account.provider',
  'diagnostics.logLevel',
  'diagnostics.exportBundle',
  'fonts',
  'snap',
  'timer',
] as const;

export type SettingId = (typeof settingIds)[number];

export function isSettingAvailable(id: SettingId, host: HostCapabilities): boolean {
  return id !== 'diagnostics.exportBundle' || host.fileExport;
}

export function settingTitle(
  id: SettingId,
  t: TFunction<'settings'>,
  details: TFunction<'details'>,
) {
  return id === 'fonts' || id === 'snap' || id === 'timer' ? details(id) : t(id);
}

export function settingShortcuts(
  t: TFunction<'settings'>,
  details: TFunction<'details'>,
  host: HostCapabilities,
) {
  return settingIds
    .filter((id) => isSettingAvailable(id, host))
    .map((id) => ({
      key: id,
      title: settingTitle(id, t, details),
    }));
}
