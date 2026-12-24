import * as t from './src/tokens.mjs';
console.log(t.presets.map(p=>p.name+' '+p.hex+' w'+t.contrast('#FFFFFF',p.hex).toFixed(2)).join('\n'));
let bad=0;
for (const th of ['light','dark']) { const T=t.themes[th];
 for (const fg of ['text','text-2','danger-text','warning','success']) for (const bg of ['stage','surface','raised','hover']) { const c=t.contrast(T[fg],T[bg]); if(c<4.5){bad++;console.log('LOW',th,fg,bg,c.toFixed(2))} }
 for (const bg of ['stage','surface','raised']) { const c=t.contrast(T['line-strong'],T[bg]); if(c<3){bad++;console.log('LOW line',th,bg,c.toFixed(2))} }
 let n=0,min=99,minu=99,mint=99; for(let r=0;r<256;r+=15)for(let g=0;g<256;g+=15)for(let b=0;b<256;b+=15){const h='#'+[r,g,b].map(v=>v.toString(16).padStart(2,'0')).join('').toUpperCase();const d=t.derive(h,th);n++;min=Math.min(min,t.contrast(d['on-accent'],h),t.contrast(d['on-accent'],d['accent-hover']),t.contrast(d['on-accent'],d['accent-pressed']));for(const g0 of['stage','surface','raised']){minu=Math.min(minu,t.contrast(d['accent-ui'],T[g0]));mint=Math.min(mint,t.contrast(d['accent-text'],T[g0]))}}
 console.log(th,n,'accents; min on-accent',min.toFixed(2),'ui',minu.toFixed(2),'text',mint.toFixed(2)); 
 for (const p of t.presets){const d=t.derive(p.hex,th); if(d['accent-ui']!==p.hex)console.log(th,p.name,'ui corrected',d['accent-ui'])}
 for (const h of ['#FFF6B8','#1A0B3B']) console.log(th,h,JSON.stringify(t.derive(h,th)));
}
console.log('bad',bad);
