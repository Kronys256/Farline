/**
 * The colour palettes of the interface (setting "Colours"). Each has a light
 * and a dark variant in styles/tokens.css; the swatch is what the settings
 * show. Chart (Relevé, the default) is Farline's own; Clay to Rainbow come from Lasso. Adding one: its two blocks in
 * tokens.css, an entry here, its name in every messages file (`palette.*`)
 * and its id in `src-tauri/src/store.rs`.
 */
export const PALETTES = [
  { id: 'releve', swatch: 'conic-gradient(#f0893c 0 50%, #1f6f8b 0)' },
  { id: 'clay', swatch: '#c9764f' },
  { id: 'cosmique', swatch: '#c084fc' },
  { id: 'arcade', swatch: '#ffcc00' },
  { id: 'controle', swatch: '#60a5fa' },
  { id: 'sauge', swatch: '#4f9e6c' },
  { id: 'arcenciel', swatch: 'conic-gradient(#ff6b6b, #ffa94d, #ffd43b, #69db7c, #4dabf7, #9775fa, #ff6b6b)' },
] as const;

export type PaletteId = (typeof PALETTES)[number]['id'];
export const DEFAULT_PALETTE: PaletteId = 'releve';

export function isPalette(value: unknown): value is PaletteId {
  return typeof value === 'string' && PALETTES.some((p) => p.id === value);
}
