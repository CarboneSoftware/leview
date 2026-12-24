// node build.mjs : writes the exported HTML, CSS, tokens.json, index.html and the canvas artboards
import { writeFileSync, mkdirSync, readFileSync, existsSync, rmSync, copyFileSync, readdirSync } from 'node:fs';
import * as tok from './src/tokens.mjs'; import * as css from './src/css.mjs'; import { ctx, resetIds } from './src/ui.mjs'; import { screens } from './src/reg.mjs'; import { gallery } from './src/gallery.mjs'; import { EXPORT, ART, WORK } from './paths.mjs'; import { resolve } from 'node:path'; import { pathToFileURL } from 'node:url';
for (const f of ['image', 'editor', 'save', 'player', 'vedit', 'music', 'info', 'start', 'settings', 'messages', 'accents', 'spanish', 'found']) if (existsSync(`src/s-${f}.mjs`)) await import(`./src/s-${f}.mjs`);
const urls = existsSync('urls.json') ? JSON.parse(readFileSync('urls.json')) : {};
const ext = Object.fromEntries(readdirSync(ART).map(f => [f.replace(/\.\w+$/, ''), f]));
const variants = screens.flatMap(s => (s.themes ?? ['light', 'dark']).map(theme => ({ ...s, theme, file: `${s.id}-${theme}` })));
const byId = new Map(); screens.forEach(s => { if (byId.has(s.id)) throw new Error('dup ' + s.id); byId.set(s.id, s); });
const stem = f => f === 'image-viewer-light' ? 'Main' : f;
const canvas = `${WORK}/canvas/project`, exp = EXPORT; mkdirSync(canvas, { recursive: true }); ['html', 'css', 'assets', 'screenshots'].forEach(d => mkdirSync(`${exp}/${d}`, { recursive: true }));
const dead = new Set(), used = new Set();
const HELM = `body{margin:0}a{color:inherit}\n${css.RESPONSIVE}`;
for (const v of variants) {
  ctx.lang = v.lang ?? 'en'; ctx.theme = v.theme; ctx.accent = v.accent ?? tok.DEFAULT_ACCENT; resetIds();
  const raw = v.fn(v); const V = tok.vars(v.theme, v.accent);
  const link = (h, f) => h.replace(/href="@@([\w-]+)@@"/g, (m, id) => { const s = byId.get(id); if (!s) { dead.add(id); return 'href="#"'; } used.add(id); return `href="${f(id + '-' + ((s.themes ?? [v.theme]).includes(v.theme) ? v.theme : s.themes[0]))}"`; });
  const pics = (h, f) => h.replace(/%%([\w-]+)%%/g, (m, n) => { if (!ext[n]) throw new Error('art ' + n); return f(n); });
  // canvas file
  const cv = pics(link(css.inline(raw, V), f => stem(f) + '.dc.html'), n => urls[n] ?? pathToFileURL(resolve(ART, ext[n])).href);
  const title = `${v.title} · ${v.theme === 'light' ? 'Light' : 'Dark'}`;
  writeFileSync(`${canvas}/${stem(v.file)}.dc.html`, `<!doctype html>\n<html lang="${ctx.lang}">\n<head>\n<meta charset="utf-8">\n<title>${title}</title>\n<script src="./support.js"></script>\n</head>\n<body>\n<x-dc>\n<helmet>\n<style>\n${HELM}\n</style>\n</helmet>\n${cv}\n</x-dc>\n<script type="text/x-dc" data-dc-script data-props='{"$preview":{"width":${v.w},"height":${v.h}}}'>\nclass Component extends DCLogic {\nrenderVals() { return {}; }\n}\n</script>\n</body>\n</html>\n`);
  // export file
  const ac = v.accent ? ` style="${Object.entries(tok.derive(v.accent, v.theme)).map(([k, x]) => `--${k}:${x}`).join(';')}"` : '';
  const ex = pics(link(raw, f => f + '.html'), n => '../assets/' + ext[n]).replace(/style="([^"]*)"/g, (m, s) => `style="${s.replace(/\{(\d+)\}/g, 'var(--sp-$1)')}"`).replace(/ style=""/g, '');
  writeFileSync(`${exp}/html/${v.file}.html`, `<!doctype html>\n<html lang="${ctx.lang}" data-theme="${v.theme}"${ac}>\n<head>\n<meta charset="utf-8">\n<meta name="viewport" content="width=device-width,initial-scale=1">\n<title>Leview · ${title}</title>\n<link rel="stylesheet" href="../css/tokens.css">\n<link rel="stylesheet" href="../css/leview.css">\n</head>\n<body>\n${ex}\n</body>\n</html>\n`);
}
// css + tokens
const block = t => Object.entries({ ...tok.themes[t], ...tok.derive(tok.DEFAULT_ACCENT, t) }).map(([k, x]) => `  --${k}: ${x};`).join('\n');
writeFileSync(`${exp}/css/tokens.css`, `/* Leview design tokens. Generated from the same source as tokens.json. */\n:root {\n${Object.entries({ ...tok.fonts, ...tok.radii }).map(([k, x]) => `  --${k}: ${x};`).join('\n')}\n${tok.spacing.map(s => `  --sp-${s}: ${s}px;`).join('\n')}\n}\n[data-theme="light"] {\n  color-scheme: light;\n${block('light')}\n}\n[data-theme="dark"] {\n  color-scheme: dark;\n${block('dark')}\n}\n`);
writeFileSync(`${exp}/css/leview.css`, `/* Leview component styles. Colours, fonts, spacing and radii come from tokens.css. */\nbody{margin:0}\n${css.sheet()}`);
writeFileSync(`${exp}/tokens.json`, JSON.stringify({ color: Object.fromEntries(['light', 'dark'].map(t => [t, { ...tok.themes[t], ...tok.derive(tok.DEFAULT_ACCENT, t) }])), accentPresets: tok.presets, typography: { families: tok.fonts, styles: tok.type }, spacing: tok.spacing, radii: tok.radii, icon: { grid: 20, stroke: 1.5 }, control: { button: 32, iconButton: 36, play: 40, titleBar: 44, barImage: 52, barPlayer: 72, sidePanel: 320 } }, null, 2) + '\n');
if (resolve(ART) !== resolve(exp, 'assets')) Object.values(ext).forEach(f => copyFileSync(`${ART}/${f}`, `${exp}/assets/${f}`));
// canvas index: one page per screen family, light row above dark row
const ORDER = ['Start and default app', 'Image viewer', 'Image editor', 'Save and print', 'Video player', 'Video editor', 'Music player', 'Audio editor', 'Information and errors', 'Settings', 'Messages', 'Accent extremes', 'Spanish', 'Foundations'];
const pages = [...new Set(screens.map(s => s.page))].sort((a, b) => ORDER.indexOf(a) - ORDER.indexOf(b)); if (pages.some(q => !ORDER.includes(q))) throw new Error('page order ' + pages); const boards = {}, notes = {}, order = []; const pid = n => n.toLowerCase().replace(/[^a-z]+/g, '-');
pages.forEach(pg => { let y = 0; for (const th of ['light', 'dark']) { const row = variants.filter(v => v.page === pg && v.theme === th); if (!row.length) continue; let x = 0, H = Math.max(...row.map(v => v.h)); if (y) y += 340; for (const v of row) { boards[stem(v.file) + '.dc.html'] = { x, y, w: v.w, h: v.h, title: v.title, page: pid(pg), expand: 'fill', ...(v.flat ? {} : { radius: 8 }), ...(/href="@@/.test(v.fn(v)) ? { is_interactive: true } : {}) }; order.push(stem(v.file) + '.dc.html'); x += v.w + 80; } notes[`${pid(pg)}-${th}`] = { x: 0, y: y - 240, text: `${pg} · ${th === 'light' ? 'Light' : 'Dark'}`, kind: 'title1', maxW: Math.max(1240, Math.min(x - 80, 2600)), page: pid(pg) }; y += H; } });
const old = existsSync('created.txt') ? readFileSync('created.txt', 'utf8') : new Date().toISOString().replace(/\.\d+Z/, 'Z'); writeFileSync('created.txt', old);
writeFileSync(`${canvas}/canvas.json`, JSON.stringify({ v: 3, createdOnFiles: { v: 1, at: old }, title: 'Leview initial build', launch: { view: 'canvas', page: 'image-viewer' }, pages: pages.map(n => ({ id: pid(n), name: n })), boards, order, notes, designSystems: [] }));
writeFileSync(`${exp}/index.html`, gallery(pages, variants));
writeFileSync(`${WORK}/list.json`, JSON.stringify(variants.map(({ id, file, w, h, page, title, req, theme, lang, accent }) => ({ id, file, stem: stem(file), w, h, page, title, req, theme, lang, accent }))));
const sz = readdirSync(canvas).reduce((a, f) => a + readFileSync(`${canvas}/${f}`).length, 0);
console.log(variants.length, 'artboards', pages.length, 'pages', (sz / 1e6).toFixed(1) + ' MB', 'dead links:', [...dead].join(' ') || 'none', ctx.miss.size ? 'untranslated: ' + JSON.stringify([...ctx.miss]) : '');
