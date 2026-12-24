import { S, screens } from './reg.mjs';
const P = 'Spanish'; const opt = { lang: 'es', themes: ['light'] };
// Same screens, Spanish text: the longest labels decide whether a layout holds.
for (const id of ['start-screen', 'default-application-suggestion', 'image-viewer-more', 'image-editor-rotate', 'image-editor-shapes', 'save-image-no-replace', 'video-player-tracks', 'video-editor-trim', 'video-editor-save-notices', 'music-player-more', 'information-panel-image', 'settings']) { const s = screens.find(x => x.id === id); S(id + '-es', P, s.title, 'FR-42, NFR-10', s.fn, { w: s.w, h: id === 'settings' ? 960 : s.h, ...opt }); }
