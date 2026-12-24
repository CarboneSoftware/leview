export const screens = [];
// id, page, title, requirement ids, frame size, body function; opt: accent, themes, lang, note
export const S = (id, page, title, req, fn, opt = {}) => screens.push({ id, page, title, req, fn, w: 1280, h: 800, ...opt });
