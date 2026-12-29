// Drive page.html in a headless browser:
//   node page.mjs DATA_DIR THREE_DIR check|loop|still|views NAME [SCALE_M] [FRAMES]
import http from 'node:http'; import fs from 'node:fs'; import path from 'node:path';
import { createRequire } from 'node:module';
const { chromium } = createRequire('/opt/node22/lib/node_modules/')('playwright');
const [data, three, what, name, scale = '0.004', arg = ''] = process.argv.slice(2);
const here = path.dirname(new URL(import.meta.url).pathname);
const type = { '.js': 'text/javascript', '.html': 'text/html', '.json': 'application/json' };
const server = http.createServer((q, r) => {
  const u = decodeURIComponent(new URL(q.url, 'http://x').pathname);
  const f = u.startsWith('/three/') ? path.join(three, u.slice(7)) : u.startsWith('/data/') ? path.join(data, u.slice(6)) : path.join(here, u);
  fs.readFile(f, (e, b) => { r.writeHead(e ? 404 : 200, { 'content-type': type[path.extname(f)] ?? 'application/octet-stream' }); r.end(e ? '' : b); });
}).listen(0);
const browser = await chromium.launch({ args: ['--use-gl=angle', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--ignore-gpu-blocklist'] });
const page = await browser.newPage();
page.on('pageerror', (e) => console.error('page:', e.message));
page.on('console', (m) => { if (m.type() === 'error' && !/404/.test(m.text())) console.error('console:', m.text().slice(0, 900)); });
await page.goto(`http://localhost:${server.address().port}/page.html`);
await page.waitForFunction('window.ready');
if (what === 'views') {
  for (const v of JSON.parse(fs.readFileSync(`${data}/views.json`))) {
    const u = await page.evaluate(async ([v]) => { await view(`/data/${v.name}.view`, v, 960, 600); return document.querySelector('canvas').toDataURL('image/png'); }, [v]);
    fs.writeFileSync(`${data}/${v.name}.png`, Buffer.from(u.split(',')[1], 'base64'));
  }
  await browser.close(); server.close(); process.exit(0);
}
console.log(name, await page.evaluate(([n, s]) => load('/data', n, s), [name, +scale]));
const shot = async (i, w, h, panels, out) => { const u = await page.evaluate(([i, w, h, p]) => { frame(i, w, h, p); return document.querySelector('canvas').toDataURL('image/png'); }, [i, w, h, panels]);
  fs.writeFileSync(out, Buffer.from(u.split(',')[1], 'base64')); };
if (what === 'check') {
  const c = JSON.parse(fs.readFileSync(`${data}/${name}.check.json`)); let worst = 0;
  for (const [t, want] of Object.entries(c.at)) { const got = await page.evaluate(([t, s]) => vertices(t, s), [+t, c.step]);
    want.forEach((p, i) => { worst = Math.max(worst, Math.hypot(...p.map((x, k) => x - got[i][k]))); }); }
  console.log('  three.js against lower.py, largest difference', worst.toExponential(2), 'm');
  for (const f of fs.readdirSync(data).filter((f) => f.startsWith(`${name}.pose`))) {
    const i = +f.match(/pose(\d+)/)[1], r = await page.evaluate(([p, i]) => depth(p, i, 640, 480), [`/data/${f}`, i]);
    console.log(`  frame ${i}`, JSON.stringify(r));
  }
} else if (what === 'still') await shot(+arg, 640, 480, ['exact', 'lit', 'heat'], `${data}/${name}.${arg}.png`);
else { const n = +arg || 100; fs.mkdirSync(`${data}/${name}.frames`, { recursive: true });
  for (let i = 0; i < n; i++) await shot(Math.round(i * 100 / n), 480, { tail: 270, elbow: 330, stalk: 420 }[name.split('_')[0]], ['exact', 'lit', 'bare'], `${data}/${name}.frames/${String(i).padStart(3, '0')}.png`); }
await browser.close(); server.close();
