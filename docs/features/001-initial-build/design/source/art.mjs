import { launch } from './src/cdp.mjs'; import { writeFileSync } from 'node:fs'; import { pathToFileURL } from 'node:url'; import { ART } from './paths.mjs';
const b = await launch(); const p = await b.newPage(); await p.goto(pathToFileURL('src/art.html').href);
for (const k of (process.argv[2] ? [process.argv[2]] : await p.eval('Object.keys(ART)'))) { const d = await p.eval(`ART['${k}']()`); const ext = d.startsWith('data:image/png') ? 'png' : 'jpg'; const buf = Buffer.from(d.split(',')[1], 'base64'); writeFileSync(`${ART}/${k}.${ext}`, buf); console.log(k, ext, buf.length >> 10, 'KB'); }
b.close(); process.exit(0);
