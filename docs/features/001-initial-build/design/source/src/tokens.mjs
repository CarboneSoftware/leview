// Leview design tokens. Single source for the canvas, the exported CSS and tokens.json.
export const lum = h => { const c = [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16) / 255).map(v => v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4); return .2126 * c[0] + .7152 * c[1] + .0722 * c[2]; };
export const contrast = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + .05) / (y + .05); };
const lin = v => v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4, gam = v => v <= .0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - .055;
export function toOklch(h) { const [r, g, b] = [1, 3, 5].map(i => lin(parseInt(h.slice(i, i + 2), 16) / 255)); const l = Math.cbrt(.4122214708 * r + .5363325363 * g + .0514459929 * b), m = Math.cbrt(.2119034982 * r + .6806995451 * g + .1073969566 * b), s = Math.cbrt(.0883024619 * r + .2817188376 * g + .6299787005 * b); const L = .2104542553 * l + .793617785 * m - .0040720468 * s, A = 1.9779984951 * l - 2.428592205 * m + .4505937099 * s, B = .0259040371 * l + .7827717662 * m - .808675766 * s; return [L, Math.hypot(A, B), Math.atan2(B, A)]; }
function rgbOf(L, C, H) { const a = C * Math.cos(H), b = C * Math.sin(H); const l = (L + .3963377774 * a + .2158037573 * b) ** 3, m = (L - .1055613458 * a - .0638541728 * b) ** 3, s = (L - .0894841775 * a - 1.291485548 * b) ** 3; return [4.0767416621 * l - 3.3077115913 * m + .2309699292 * s, -1.2684380046 * l + 2.6097574011 * m - .3413193965 * s, -.0041960863 * l - .7034186147 * m + 1.707614701 * s]; }
export function fromOklch(L, C, H) { let c = C; for (let i = 0; i < 60; i++) { const v = rgbOf(L, c, H); if (v.every(x => x >= -.0005 && x <= 1.0005)) break; c *= .94; } return '#' + rgbOf(L, c, H).map(v => Math.round(255 * Math.min(1, Math.max(0, gam(Math.min(1, Math.max(0, v)))))).toString(16).padStart(2, '0')).join('').toUpperCase(); }
export const mixHex = (a, b, t) => '#' + [1, 3, 5].map(i => { const x = parseInt(a.slice(i, i + 2), 16), y = parseInt(b.slice(i, i + 2), 16); return Math.round(x + (y - x) * t).toString(16).padStart(2, '0'); }).join('').toUpperCase();

export const themes = {
  light: { stage: '#E3E3E3', surface: '#F7F7F7', raised: '#FFFFFF', hover: '#EAEAEA', pressed: '#DDDDDD', line: '#D2D2D2', 'line-strong': '#7A7A7A', text: '#1A1A1A', 'text-2': '#555555', 'text-off': '#9A9A9A', danger: '#B3261E', 'danger-text': '#A8221A', 'on-danger': '#FFFFFF', 'danger-hover': '#96201A', 'close-hover': '#C42B1C', warning: '#7D4E00', success: '#1E6B3A', scrim: 'rgba(20,20,20,.45)', 'check-a': '#FFFFFF', 'check-b': '#D4D4D4', shadow: '0 2px 8px rgba(0,0,0,.18)' },
  dark: { stage: '#101010', surface: '#1B1B1B', raised: '#262626', hover: '#313131', pressed: '#3C3C3C', line: '#3A3A3A', 'line-strong': '#8A8A8A', text: '#F3F3F3', 'text-2': '#B4B4B4', 'text-off': '#6E6E6E', danger: '#B3261E', 'danger-text': '#FF9C92', 'on-danger': '#FFFFFF', 'danger-hover': '#96201A', 'close-hover': '#C42B1C', warning: '#F2C14E', success: '#7FD19B', scrim: 'rgba(0,0,0,.6)', 'check-a': '#3A3A3A', 'check-b': '#2A2A2A', shadow: '0 2px 8px rgba(0,0,0,.5)' },
};
const GROUNDS = ['stage', 'surface', 'raised'];
function pull(hex, theme, min) { const T = themes[theme], ok = h => GROUNDS.every(g => contrast(h, T[g]) >= min); if (ok(hex)) return hex; let [L, C, H] = toOklch(hex); const step = theme === 'light' ? -.004 : .004; for (let i = 0; i < 260; i++) { L += step; const h = fromOklch(Math.min(1, Math.max(0, L)), C, H); if (ok(h)) return h; } return theme === 'light' ? '#000000' : '#FFFFFF'; }
// accent: the user's colour, untouched. The other five are always derived from it.
export function derive(hex, theme) {
  const on = contrast('#FFFFFF', hex) >= 4.5 ? '#FFFFFF' : '#000000', other = on === '#FFFFFF' ? '#000000' : '#FFFFFF';
  // Hover moves away from the label colour; colours already at that extreme move towards it instead.
  const away = contrast(hex, other) < 1.6 ? on : other;
  return { accent: hex, 'on-accent': on, 'accent-hover': mixHex(hex, away, .14), 'accent-pressed': mixHex(hex, away, .24), 'accent-ui': pull(hex, theme, 3), 'accent-text': pull(hex, theme, 4.5) };
}
// Presets: one luminance (about 0.17), so every one passes in both themes without correction.
function preset(hue, chroma) { const H = hue * Math.PI / 180; let lo = .3, hi = .8; for (let i = 0; i < 40; i++) { const m = (lo + hi) / 2; lum(fromOklch(m, chroma, H)) > .17 ? hi = m : lo = m; } return fromOklch(lo, chroma, H); }
export const presets = [['Teal', 205, .105], ['Blue', 256, .16], ['Violet', 296, .17], ['Magenta', 344, .19], ['Red', 24, .19], ['Orange', 48, .15], ['Olive', 108, .12], ['Green', 152, .14], ['Graphite', 0, 0]].map(([n, h, c]) => ({ name: n, hex: preset(h, c) }));
export const DEFAULT_ACCENT = presets[0].hex;
export const spacing = [2, 4, 8, 12, 16, 24, 32, 48];
export const radii = { 'r-control': '4px', 'r-panel': '8px', 'r-full': '999px' };
export const type = {
  caption: { size: 12, line: 16, weight: 400, use: 'Hints, shortcuts, field labels' },
  body: { size: 14, line: 20, weight: 400, use: 'Everything by default' },
  strong: { size: 14, line: 20, weight: 600, use: 'File name, buttons, section labels' },
  subtitle: { size: 18, line: 24, weight: 600, use: 'Dialog titles, artist' },
  title: { size: 24, line: 32, weight: 600, use: 'Errors, settings title' },
  display: { size: 32, line: 40, weight: 600, use: 'Start screen, song title' },
};
export const fonts = { font: "'Segoe UI Variable Text','Segoe UI',system-ui,sans-serif", 'font-display': "'Segoe UI Variable Display','Segoe UI',system-ui,sans-serif" };
export function vars(theme, accent = DEFAULT_ACCENT) { const o = { ...themes[theme], ...derive(accent, theme), ...radii, ...fonts }; spacing.forEach(s => o['sp-' + s] = s + 'px'); return o; }
