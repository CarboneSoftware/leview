// Minimal Chrome DevTools driver. Run node with --experimental-websocket.
import { spawn } from 'node:child_process';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const EXE = 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe';
export async function launch(port = 9333) {
  const dir = mkdtempSync(join(tmpdir(), 'lv-edge-'));
  const p = spawn(EXE, ['--headless=new', `--remote-debugging-port=${port}`, `--user-data-dir=${dir}`, '--no-first-run', '--hide-scrollbars', '--allow-file-access-from-files', '--force-color-profile=srgb', 'about:blank'], { stdio: 'ignore' });
  let v;
  for (let i = 0; i < 80; i++) { try { v = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json(); break; } catch { await new Promise(r => setTimeout(r, 150)); } }
  if (!v) throw new Error('browser did not start');
  const newPage = async () => {
    const t = await (await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: 'PUT' })).json();
    const ws = new WebSocket(t.webSocketDebuggerUrl);
    await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
    let id = 0; const wait = new Map(), ev = new Map();
    ws.onmessage = m => { const d = JSON.parse(m.data); if (d.id) { const w = wait.get(d.id); wait.delete(d.id); d.error ? w.j(new Error(JSON.stringify(d.error))) : w.r(d.result); } else (ev.get(d.method) || []).splice(0).forEach(f => f(d.params)); };
    const send = (method, params = {}) => new Promise((r, j) => { wait.set(++id, { r, j }); ws.send(JSON.stringify({ id, method, params })); });
    const once = m => new Promise(r => { if (!ev.has(m)) ev.set(m, []); ev.get(m).push(r); });
    await send('Page.enable'); await send('Runtime.enable');
    return {
      send,
      async goto(url) { const l = once('Page.loadEventFired'); await send('Page.navigate', { url }); await l; },
      async size(w, h, dpr = 1) { await send('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: dpr, mobile: false }); },
      async eval(expression) { const r = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text); return r.result.value; },
      async shot(opt = {}) { return Buffer.from((await send('Page.captureScreenshot', { format: 'png', ...opt })).data, 'base64'); },
    };
  };
  return { newPage, close: () => p.kill() };
}
