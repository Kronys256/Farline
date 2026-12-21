/*
 * Contrast of every colour pair the interface relies on, in both themes,
 * read straight from tokens.css: WCAG AA, 4.5:1 for text and 3:1 for
 * component edges and map marks (1.4.11).
 */
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Vitest runs from ui/; CSS imports are stubbed there, so read the file itself.
const css = readFileSync(resolve(process.cwd(), 'src/styles/tokens.css'), 'utf8');

function block(selector: RegExp): Record<string, string> {
  const match = selector.exec(css);
  if (!match) throw new Error(`no block for ${selector}`);
  const body = css.slice(match.index + match[0].length, css.indexOf('}', match.index));
  const vars: Record<string, string> = {};
  for (const m of body.matchAll(/--([\w-]+):\s*(#[0-9a-f]{6})\s*;/gi)) vars[m[1] as string] = m[2] as string;
  return vars;
}

function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  }) as [number, number, number];
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
}

const TEXT: [string, string][] = [
  ['ink', 'paper'],
  ['ink-2', 'paper'],
  ['ink', 'surface'],
  ['ink-2', 'surface'],
  ['ink', 'land'],
  ['ink-2', 'land'],
  ['ink', 'panel'], // cards
  ['ink-2', 'panel'],
  ['ink-2', 'panel-2'], // fields
  ['balise-text', 'paper'],
  ['balise-text', 'panel'],
  ['carmine', 'paper'],
  ['carmine', 'surface'],
  ['carmine', 'panel'],
  ['ok', 'panel'],
  ['on-balise', 'balise'],
  ['on-accent', 'accent-fill'], // the main button
  ['paper', 'ink'],
  ['on-carmine', 'carmine'],
];

const GRAPHICS: [string, string][] = [
  ['balise', 'water'], // the course and the destination when connected
  ['balise', 'land'],
  ['carmine', 'water'],
  ['ink', 'water'],
  ['coast', 'water'],
];

const PALETTES = [...css.matchAll(/\[data-palette='(\w+)'\]\[data-theme='light'\]/g)].map((m) => m[1] as string);

const THEMES: [string, Record<string, string>][] = PALETTES.flatMap((p): [string, Record<string, string>][] =>
  (['light', 'dark'] as const).map((t) => [
    `${p} ${t}`,
    block(new RegExp(`\\[data-palette='${p}'\\]\\[data-theme='${t}'\\]\\s*\\{`)),
  ]),
);

it('has Clay, the palettes of Lasso and Chart', () => {
  expect(PALETTES).toEqual(['clay', 'cosmique', 'arcade', 'controle', 'sauge', 'arcenciel', 'releve']);
});

describe.each(THEMES)('%s theme', (_, vars) => {
  it.each(TEXT)('text %s on %s reaches 4.5:1', (fg, bg) => {
    expect(contrast(vars[fg] as string, vars[bg] as string)).toBeGreaterThanOrEqual(4.5);
  });

  it.each(GRAPHICS)('mark %s on %s reaches 3:1', (fg, bg) => {
    expect(contrast(vars[fg] as string, vars[bg] as string)).toBeGreaterThanOrEqual(3);
  });

  // A city mark is its fill, or else its edge where the fill is too faint.
  it.each(['land', 'water'])('city marks stand out on %s', (bg) => {
    const best = Math.max(contrast(vars.city as string, vars[bg] as string), contrast(vars['city-edge'] as string, vars[bg] as string));
    expect(best).toBeGreaterThanOrEqual(3);
  });
});
