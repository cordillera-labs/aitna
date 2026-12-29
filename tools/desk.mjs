import { createRequire } from 'node:module';
const { chromium } = createRequire(import.meta.url)('playwright');
const b=await chromium.launch({args:['--use-angle=swiftshader','--enable-unsafe-swiftshader']});const p=await b.newPage({viewport:{width:1100,height:800},reducedMotion:'reduce'});p.on('pageerror',e=>console.log('ERR',String(e)));
await p.goto('http://127.0.0.1:5198/stewart_platform/');await p.waitForFunction(()=>document.querySelector('aitna-view').shadowRoot.querySelector('.layout.ready'));
const i=p.locator('.panel input[type=range]').nth(0);const r=await i.boundingBox();const w=p.evaluate(()=>new Promise(f=>document.querySelector('aitna-view').addEventListener('aitna-pose',()=>f('posed'),{once:true})));
await p.mouse.move(r.x+r.width/2,r.y+r.height/2);await p.mouse.down();await p.mouse.move(r.x+r.width*.8,r.y+r.height/2,{steps:6});await p.mouse.up();console.log('mouse drag',await i.inputValue(),await w);await p.keyboard.press('ArrowLeft');console.log('key',await i.inputValue());
await p.screenshot({path:'/tmp/claude-0/s/123758106322/scratchpad/shots/desk.png'});await b.close();
