import { S } from './reg.mjs'; import { viewer } from './s-image.mjs'; import { infoImg } from './s-info.mjs'; import { player } from './s-player.mjs'; import { music, queue } from './s-music.mjs'; import { settings } from './s-settings.mjs'; import { vedit } from './s-vedit.mjs'; import { note } from './ui.mjs';
const P = 'Accent extremes';
for (const [k, label, accent] of [['very-light', 'very light accent', '#FFF6B8'], ['very-dark', 'very dark accent', '#1A0B3B']]) {
  S(`image-viewer-accent-${k}`, P, `Image viewer, ${label}`, 'FR-40, NFR-11', () => viewer({ info: true, side: infoImg({ sel: true }) }), { accent });
  S(`video-player-accent-${k}`, P, `Video player, ${label}`, 'FR-40, NFR-11', () => player({ speed: '1.5x', over: note({ i: 'check', tone: 'success', text: 'Frame saved as Bay crossing 4.00.png', act: 'Show in folder' }) }), { accent });
  S(`music-player-accent-${k}`, P, `Music player, ${label}`, 'FR-40, NFR-11', () => music({ queueOn: true, repeat: 'all', side: queue() }), { accent, w: 960, h: 640 });
  S(`video-editor-accent-${k}`, P, `Video editor, ${label}`, 'FR-40, NFR-11', () => vedit(), { accent });
  S(`settings-accent-${k}`, P, `Settings, ${label}`, 'FR-40, NFR-11', () => settings({ accent: -1 }), { accent, w: 840, h: 924 });
}
