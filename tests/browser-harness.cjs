// Isolated test origin. This module is never part of the production webview.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const read = (file) => fs.readFileSync(path.join(__dirname, file), 'utf8');
const catalogs = Object.fromEntries(
  fs
    .readdirSync(path.join(__dirname, '../locales'))
    .filter((file) => file.endsWith('.json'))
    .map((file) => [file.slice(0, -5), JSON.parse(read('../locales/' + file))]),
);
const adapter = `
  window.changes=[];
  window.reads=0;
  window.hardware=null;
  window.__TAURI__={core:{Channel: class {}, async invoke(name,args) {
    if(!window.hardware) {
      ${read('tables.js')}
      ${read('fixture.js')}
      window.hardware=fixture;
      window.tables=fixtureTables;
    }
    const hw=window.hardware;
    switch(name) {
      case 'initialize':
        return {biosAvailable:true,page:'overview',version:'0.7.0',appearance:{theme:'dark',language:'it'},locale:'it',catalogs:${JSON.stringify(catalogs)},tables:window.tables,capture:false};
      case 'sample': (window.sampleTimes ??= []).push(performance.now()); window.samples = (window.samples || 0) + 1; return hw.sample();
      case 'controls': {
        window.reads++;
        const value=hw.controls();
        if (window.delayRead) {
          window.delayRead=false;
          await new Promise(resolve=>{window.finishRead=resolve});
        }
        if (window.failRead) throw Error('Read failed');
        return value;
      }
      case 'apply':
        window.changes.push(args.change);
        if (window.delayDisplay && args.change.kind === 'display') {
          window.delayDisplay=false;
          await new Promise(resolve=>{window.finishDisplayWrite=resolve});
        }
        if (window.failChange) throw Error('Denied');
        return hw.apply(args.change);
      case 'inspect':return hw.inspect(args.what);
      default:throw Error('Unknown command '+name);
    }
  }}};
`;

async function attach(page) {
  await page.addInitScript({ content: adapter });
  // Match the webview's single origin. Chromium isolates file: images from canvas export.
  const ui = path.resolve(__dirname, '../ui');
  await page.route('**/*', (route) => {
    const url = new URL(route.request().url());
    const file = path.join(ui, url.pathname);
    if (url.origin !== 'https://xmg.test' || !file.startsWith(ui + path.sep)) return route.abort();
    return route.fulfill({ path: file });
  });
  await page.goto('https://xmg.test/index.html');
}
module.exports = { catalogs, attach };
