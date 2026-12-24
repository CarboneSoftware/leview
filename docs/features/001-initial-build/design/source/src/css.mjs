// Component styles: one flat class each. {8} means var(--sp-8). Order matters: later classes win.
export const C = {
  win: 'position:relative;box-sizing:border-box;width:100%;height:100vh;min-height:420px;display:flex;flex-direction:column;overflow:hidden;background:var(--surface);color:var(--text);font-family:var(--font);font-size:14px;line-height:20px;font-weight:400;text-align:left',
  // type
  't-caption': 'font-size:12px;line-height:16px', 't-strong': 'font-weight:600', 't-subtitle': 'font-family:var(--font-display);font-size:18px;line-height:24px;font-weight:600', 't-title': 'font-family:var(--font-display);font-size:24px;line-height:32px;font-weight:600', 't-display': 'font-family:var(--font-display);font-size:32px;line-height:40px;font-weight:600',
  't-2': 'color:var(--text-2)', 't-num': 'font-variant-numeric:tabular-nums', 't-cut': 'min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap', 't-m0': 'margin:0', 't-err': 'color:var(--danger-text)', 't-ok': 'color:var(--success)',
  // chrome
  tb: 'position:relative;z-index:3;flex:none;box-sizing:border-box;height:44px;display:flex;align-items:center;gap:{4};padding-left:{16};background:var(--surface)',
  'tb-name': 'flex:1 1 0;min-width:0;display:flex;align-items:center;gap:{12}',
  caps: 'display:flex;margin-left:{4}', cap: 'box-sizing:border-box;width:46px;height:44px;border:0;padding:0;background:transparent;color:var(--text);display:flex;align-items:center;justify-content:center',
  body: 'flex:1 1 0;min-height:0;display:flex;position:relative',
  stage: 'flex:1 1 0;min-width:0;position:relative;overflow:hidden;background:var(--stage);display:flex;align-items:center;justify-content:center',
  bar: 'position:relative;z-index:3;flex:none;box-sizing:border-box;display:flex;align-items:center;gap:{4};min-height:52px;padding:0 {12};background:var(--surface)',
  'bar-tl': 'padding-top:20px;min-height:72px', grow: 'flex:1 1 0;min-width:0', grp: 'display:flex;align-items:center;gap:{4}', 'grp-8': 'gap:{8}',
  vline: 'flex:none;width:1px;height:20px;background:var(--line);margin:0 {4}',
  // buttons
  ib: 'position:relative;flex:none;box-sizing:border-box;width:36px;height:36px;padding:0;border:0;border-radius:var(--r-control);background:transparent;color:var(--text);display:inline-flex;align-items:center;justify-content:center;text-decoration:none;cursor:pointer',
  'ib-w': 'width:auto;padding:0 {8};gap:{8};font-family:var(--font);font-size:14px;line-height:20px;font-weight:400;font-variant-numeric:tabular-nums;white-space:nowrap',
  'ib-on': 'background:var(--hover);box-shadow:inset 0 -2px 0 var(--accent-ui)', 'ib-hover': 'background:var(--hover)', 'ib-press': 'background:var(--pressed)', 'ib-off': 'color:var(--text-off);cursor:default', 'ib-s': 'width:28px;height:28px',
  playb: 'width:40px;height:40px;border:1px solid var(--accent-ui);border-radius:var(--r-full);background:var(--accent);color:var(--on-accent)',
  'playb-off': 'width:40px;height:40px;border:1px solid var(--line-strong);border-radius:var(--r-full)',
  btn: 'box-sizing:border-box;min-height:32px;padding:5px {16};border:1px solid var(--line-strong);border-radius:var(--r-control);background:var(--raised);color:var(--text);font-family:var(--font);font-size:14px;line-height:20px;font-weight:600;display:inline-flex;align-items:center;justify-content:center;gap:{8};text-decoration:none;white-space:nowrap;cursor:pointer',
  'btn-primary': 'background:var(--accent);color:var(--on-accent);border-color:var(--accent-ui)', 'btn-danger': 'background:var(--danger);color:var(--on-danger);border-color:var(--danger-text)', 'btn-quiet': 'background:transparent;border-color:transparent;padding:5px {8}', 'btn-off': 'color:var(--text-off);border-color:var(--line);background:transparent;cursor:default',
  'btn-hover': 'background:var(--accent-hover)', 'btn-press': 'background:var(--accent-pressed)', 'btn-hover-n': 'background:var(--hover)', link: 'color:var(--accent-text);text-decoration:underline;text-underline-offset:2px;background:transparent;border:0;padding:0;font-family:var(--font);font-size:14px;line-height:20px;cursor:pointer;display:inline-flex;align-items:center;gap:{4}',
  focus: 'outline:2px solid var(--text);outline-offset:2px',
  // sliders
  rail: 'position:relative;box-sizing:border-box;height:20px;display:block;flex:none', 'rail-in': 'position:absolute;inset:0;width:100%;height:100%;margin:0;opacity:0;cursor:pointer',
  track: 'position:absolute;left:0;right:0;top:9px;height:2px;border-radius:var(--r-full);background:var(--line-strong);pointer-events:none', fill: 'position:absolute;left:0;top:8px;height:4px;border-radius:var(--r-full);background:var(--accent-ui);pointer-events:none',
  knob: 'position:absolute;top:3px;width:14px;height:14px;margin-left:-7px;box-sizing:border-box;border-radius:var(--r-full);background:var(--accent-ui);border:2px solid var(--surface);pointer-events:none', tl: 'position:absolute;left:{16};right:{16};top:2px',
  // forms
  lab: 'display:block;font-size:12px;line-height:16px;color:var(--text-2)', inp: 'box-sizing:border-box;width:100%;min-width:0;height:32px;padding:0 {8};border:1px solid var(--line-strong);border-radius:var(--r-control);background:var(--raised);color:var(--text);font-family:var(--font);font-size:14px;line-height:20px;display:flex;align-items:center;justify-content:space-between;gap:{8};text-align:left',
  'inp-focus': 'border-color:var(--accent-ui);box-shadow:inset 0 -1px 0 var(--accent-ui)', stack: 'display:flex;flex-direction:column', 's-4': 'gap:{4}', 's-8': 'gap:{8}', 's-12': 'gap:{12}', 's-16': 'gap:{16}', 's-24': 'gap:{24}', row: 'display:flex;align-items:center', between: 'justify-content:space-between', wrap: 'flex-wrap:wrap',
  seg: 'box-sizing:border-box;display:flex;border:1px solid var(--line-strong);border-radius:var(--r-control);overflow:hidden;background:var(--raised)', 'seg-i': 'box-sizing:border-box;flex:1 1 auto;min-height:30px;border:0;padding:4px {12};background:transparent;color:var(--text);font-family:var(--font);font-size:14px;line-height:20px;font-weight:400;display:flex;align-items:center;justify-content:center;gap:{8};white-space:nowrap;cursor:pointer', 'seg-on': 'background:var(--accent);color:var(--on-accent);font-weight:600;box-shadow:0 0 0 1px var(--accent-ui)', 'seg-off': 'color:var(--text-off)',
  sw: 'position:relative;flex:none;box-sizing:border-box;width:40px;height:20px;padding:0;border:1px solid var(--line-strong);border-radius:var(--r-full);background:var(--raised);cursor:pointer', 'sw-on': 'background:var(--accent);border-color:var(--accent-ui)', 'sw-k': 'position:absolute;top:3px;left:3px;width:12px;height:12px;border-radius:var(--r-full);background:var(--line-strong)', 'sw-kon': 'left:auto;right:3px;background:var(--on-accent)',
  // surfaces
  side: 'flex:none;box-sizing:border-box;width:320px;display:flex;flex-direction:column;background:var(--surface);border-left:1px solid var(--line)', 'side-h': 'flex:none;box-sizing:border-box;height:44px;padding:0 {4} 0 {16};display:flex;align-items:center;justify-content:space-between', 'side-b': 'flex:1 1 0;min-height:0;overflow-y:auto;padding:{4} {16} {16};display:flex;flex-direction:column;gap:{16}',
  menu: 'position:absolute;z-index:6;box-sizing:border-box;min-width:240px;padding:{4};background:var(--raised);border:1px solid var(--line);border-radius:var(--r-panel);box-shadow:var(--shadow);display:flex;flex-direction:column', mi: 'box-sizing:border-box;width:100%;min-height:36px;padding:{8};border:0;border-radius:var(--r-control);background:transparent;color:var(--text);font-family:var(--font);font-size:14px;line-height:20px;display:flex;align-items:center;gap:{12};text-align:left;text-decoration:none;cursor:pointer', msep: 'height:1px;background:var(--line);margin:{4} {8}', mh: 'padding:{8} {8} {4};font-size:12px;line-height:16px;color:var(--text-2)',
  tip: 'position:absolute;z-index:7;box-sizing:border-box;padding:{4} {8};background:var(--raised);color:var(--text);border:1px solid var(--line);border-radius:var(--r-control);box-shadow:var(--shadow);font-size:12px;line-height:16px;white-space:nowrap;display:flex;gap:{8}',
  note: 'position:absolute;z-index:5;left:{16};bottom:{16};max-width:calc(100% - 32px);box-sizing:border-box;min-height:44px;padding:{4} {4} {4} {12};background:var(--raised);color:var(--text);border:1px solid var(--line);border-radius:var(--r-panel);box-shadow:var(--shadow);display:flex;align-items:center;gap:{8}',
  scrim: 'position:absolute;z-index:10;inset:0;background:var(--scrim);display:flex;align-items:center;justify-content:center;padding:{16};box-sizing:border-box', dlg: 'box-sizing:border-box;max-width:100%;max-height:100%;overflow:auto;background:var(--raised);color:var(--text);border:1px solid var(--line);border-radius:var(--r-panel);box-shadow:var(--shadow);display:flex;flex-direction:column', 'dlg-b': 'padding:{24} {24} {16};display:flex;flex-direction:column;gap:{16}', 'dlg-f': 'padding:{8} {24} {24};display:flex;align-items:center;gap:{8};flex-wrap:wrap;justify-content:flex-end',
  hint: 'display:flex;gap:{8};align-items:flex-start;font-size:14px;line-height:20px',
  // data lists
  dl: 'margin:0;display:grid;grid-template-columns:112px minmax(0,1fr);column-gap:{12};row-gap:{8}', dt: 'margin:0;color:var(--text-2)', dd: 'margin:0;overflow-wrap:anywhere;user-select:text', h3: 'margin:0;font-size:14px;line-height:20px;font-weight:600', hr: 'flex:none;height:1px;border:0;margin:0;background:var(--line)',
  key: 'margin-left:auto;padding-left:{16};color:var(--text-2);font-size:12px;line-height:16px;white-space:nowrap',
};
export const STATES = `
/* Interaction states */
.ib:hover,.mi:hover,.cap:hover{background:var(--hover)}.ib:active,.mi:active{background:var(--pressed)}
.cap-x:hover{background:var(--close-hover);color:#fff}
.btn:hover{background:var(--hover)}.btn:active{background:var(--pressed)}
.playb:hover,.btn-primary:hover{background:var(--accent-hover)}.playb:active,.btn-primary:active{background:var(--accent-pressed)}
.btn-danger:hover{background:var(--danger-hover)}.btn-off,.btn-off:hover,.ib-off,.ib-off:hover{background:transparent}
.seg-i:hover{background:var(--hover)}.seg-on:hover{background:var(--accent-hover)}
.ib:focus-visible,.btn:focus-visible,.mi:focus-visible,.link:focus-visible,.sw:focus-visible,.inp:focus-visible,.swatch:focus-visible{outline:2px solid var(--text);outline-offset:2px}
.cap:focus-visible,.seg-i:focus-visible{outline:2px solid var(--text);outline-offset:-3px}
.rail-in:focus-visible~.knob{outline:2px solid var(--text);outline-offset:1px}
::selection{background:var(--accent);color:var(--on-accent)}`;
export const RESPONSIVE = `@media (max-width:900px){.r-900{display:none!important}}
@media (max-width:640px){.r-640{display:none!important}.r-side{position:absolute;z-index:4;top:0;bottom:0;right:0;width:min(320px,100%)!important}.r-col{flex-direction:column!important;align-items:stretch!important}.r-w{width:100%!important}}`;
const sp = s => s.replace(/\{(\d+)\}/g, 'var(--sp-$1)');
export const sheet = () => Object.entries(C).map(([k, v]) => `.${k}{${sp(v)}}`).join('\n') + '\n' + STATES + '\n\n/* Narrow windows */\n' + RESPONSIVE + '\n';
// Canvas build: classes become inline styles with the token values of one theme.
export function inline(html, V) {
  const res = s => { let o = sp(s); for (let i = 0; i < 3 && o.includes('var('); i++) o = o.replace(/var\(--([\w-]+)\)/g, (m, k) => { if (!(k in V)) throw new Error('token ' + k); return V[k]; }); return o; };
  return html.replace(/<([a-z][\w-]*)((?:\s+[\w:-]+(?:="[^"]*")?)*)\s*(\/?)>/gi, (m, tag, attrs, sl) => {
    const cm = attrs.match(/\sclass="([^"]*)"/), sm = attrs.match(/\sstyle="([^"]*)"/); if (!cm && !sm) return m;
    const cls = cm ? cm[1].split(/\s+/).filter(Boolean) : []; const known = Object.keys(C).filter(k => cls.includes(k)); const unk = cls.filter(c => !(c in C) && !/^(r-|swatch|cap-x)/.test(c)); if (unk.length) throw new Error('class ' + unk);
    const decl = new Map(); [...known.map(k => C[k]), sm ? sm[1] : ''].join(';').split(/;(?![^(]*\))/).forEach(d => { const i = d.indexOf(':'); if (i > 0) { const p = d.slice(0, i).trim(); decl.delete(p); decl.set(p, d.slice(i + 1).trim()); } });
    const keep = cls.filter(c => c.startsWith('r-')); let a = attrs.replace(/\s(class|style)="[^"]*"/g, '');
    return `<${tag}${a}${keep.length ? ` class="${keep.join(' ')}"` : ''} style="${res([...decl].map(([p, v]) => p + ':' + v).join(';'))}"${sl ? ' /' : ''}>`;
  });
}
