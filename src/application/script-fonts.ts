export const fontScripts = ['zh', 'ja', 'ko', 'latin'] as const;
export type ScriptFonts = Partial<Record<(typeof fontScripts)[number], string>>;

export function normalizeScriptFonts(value: unknown): ScriptFonts {
  if (!value || typeof value !== 'object') return {};
  return Object.fromEntries(
    fontScripts.flatMap((key) => {
      const name = (value as ScriptFonts)[key];
      return typeof name === 'string' && /^[\p{L}\p{M}\p{N} ._()-]{1,96}$/u.test(name.trim())
        ? [[key, name.trim()]]
        : [];
    }),
  );
}

const han = 'U+3400-4DBF,U+4E00-9FFF,U+F900-FAFF,U+20000-323AF';
const ranges = {
  zh: han,
  ja: 'U+3040-30FF,U+31F0-31FF,U+FF66-FF9F',
  ko: 'U+1100-11FF,U+3130-318F,U+A960-A97F,U+AC00-D7FF',
  latin: 'U+0020-024F,U+1E00-1EFF',
};

export function applyScriptFonts(fonts: ScriptFonts): string {
  const entries = Object.entries(normalizeScriptFonts(fonts)) as [keyof ScriptFonts, string][];
  let style = document.getElementById('yaqmc-script-fonts');
  if (!entries.length) {
    style?.remove();
    return '';
  }
  const face = (alias: string, name: string, range: string) =>
    `@font-face{font-family:"${alias}";src:local("${name}");font-weight:100 900;unicode-range:${range}}`;
  const css = entries
    .map(
      ([key, name]) =>
        face('YAQMC Scripts', name, ranges[key]) +
        (key === 'ja' || key === 'ko'
          ? face(`YAQMC Han ${key}`, name, han) +
            `:lang(${key}) { --lyric-han: "YAQMC Han ${key}", }`
          : ''),
    )
    .join('\n');
  if (!style) {
    style = document.createElement('style');
    style.id = 'yaqmc-script-fonts';
    document.head.append(style);
  }
  if (style.textContent !== css) style.textContent = css;
  return '"YAQMC Scripts", ';
}
