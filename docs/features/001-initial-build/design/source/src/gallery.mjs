// index.html: every screen and state on one page, one theme at a time.
const slug = n => n.toLowerCase().replace(/[^a-z]+/g, '-');
export function gallery(pages, variants) {
  const by = p => { const m = new Map(); variants.filter(v => v.page === p).forEach(v => m.set(v.id, { ...(m.get(v.id) ?? v), themes: [...(m.get(v.id)?.themes ?? []), v.theme] })); return [...m.values()]; };
  const card = v => { const one = v.themes.length === 1; return `<li class="card"${v.w < 700 ? ' data-narrow' : ''}><a href="html/${v.id}-light.html" data-id="${v.id}"${one ? ' data-one' : ''}><span class="shot"><img loading="lazy" src="screenshots/${v.id}-light.png" width="${v.w}" height="${v.h}" alt=""></span><span class="name">${v.title}</span></a><span class="meta">${v.id}${one ? ' · light only' : ''}</span><span class="meta">${v.req}</span></li>`; };
  return `<!doctype html>
<html lang="en" data-theme="light">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Leview · Screens of feature 001</title>
<link rel="stylesheet" href="css/tokens.css">
<style>
body{margin:0;background:var(--surface);color:var(--text);font:14px/20px var(--font)}
header{position:sticky;top:0;z-index:1;display:flex;flex-wrap:wrap;gap:8px 16px;align-items:center;justify-content:space-between;padding:12px 24px;background:var(--surface);border-bottom:1px solid var(--line)}
h1{margin:0;font:600 18px/24px var(--font-display)}
h2{margin:0 0 16px;font:600 24px/32px var(--font-display);scroll-margin-top:80px}
.themes{display:flex;border:1px solid var(--line-strong);border-radius:4px;overflow:hidden}
.themes button{min-height:32px;padding:0 16px;border:0;background:var(--raised);color:var(--text);font:inherit;cursor:pointer}
.themes button[aria-pressed=true]{background:var(--accent);color:var(--on-accent);font-weight:600}
nav{display:flex;flex-wrap:wrap;gap:4px 16px;padding:16px 24px 0}
a{color:var(--accent-text)}
:focus-visible{outline:2px solid var(--text);outline-offset:2px}
section{padding:32px 24px 0}
section:last-of-type{padding-bottom:48px}
ul{list-style:none;margin:0;padding:0;display:grid;grid-template-columns:repeat(auto-fill,minmax(min(100%,300px),1fr));gap:24px;align-items:start}
.card{display:flex;flex-direction:column;min-width:0}
.card a{color:inherit;text-decoration:none}
.card a:hover .name{text-decoration:underline}
.shot{display:block;border:1px solid var(--line);border-radius:4px;overflow:hidden;background:var(--stage)}
.shot img{display:block;width:100%;height:auto}
.card[data-narrow] img{width:auto;max-width:100%;max-height:360px;margin:0 auto}
.name{display:block;margin-top:8px;font-weight:600}
.meta{color:var(--text-2);font-size:12px;line-height:16px;overflow-wrap:anywhere}
@media (max-width:640px){header,nav,section{padding-left:16px;padding-right:16px}nav a{padding:4px 0}}
</style>
</head>
<body>
<header><h1>Leview, feature 001 Initial build</h1><div class="themes" role="group" aria-label="Theme"><button type="button" data-t="light" aria-pressed="true">Light</button><button type="button" data-t="dark" aria-pressed="false">Dark</button></div></header>
<nav aria-label="Screens">${pages.map(p => `<a href="#${slug(p)}">${p}</a>`).join('')}</nav>
<main>
${pages.map(p => `<section aria-labelledby="${slug(p)}"><h2 id="${slug(p)}">${p}</h2><ul>\n${by(p).map(card).join('\n')}\n</ul></section>`).join('\n')}
</main>
<script>
const buttons = document.querySelectorAll('[data-t]');
buttons.forEach(b => b.addEventListener('click', () => {
  const t = b.dataset.t; document.documentElement.dataset.theme = t;
  buttons.forEach(x => x.setAttribute('aria-pressed', x === b));
  document.querySelectorAll('[data-id]:not([data-one])').forEach(a => { a.href = 'html/' + a.dataset.id + '-' + t + '.html'; a.querySelector('img').src = 'screenshots/' + a.dataset.id + '-' + t + '.png'; });
}));
</script>
</body>
</html>
`;
}
