// Checks the web page in a real Chrome against the command line tool.
//
//   node scripts/check_web.mjs [dev1 dev2 ... or file.dem ...]
//
// For every demo in demos.local.json, or only those that are named, it opens the page, gives it the file the way a
// person would, picks a player and uses the download buttons. Then it compares:
//   - the review on the page with `cs2demo report`
//   - the JSON download with match, stats, review, usage and heatmap
//   - every tick of the player in the CSV download with `cs2demo ticks`
// It also looks at every network request, because the demo must not leave the browser.
//
// Needs Node 22 or newer, Chrome, `cargo build --release` and scripts/build_web.py.
// PLAYER and CHROME can be set as environment variables, and SITE to the address of the
// published page (with a / at the end) to check that one instead of my local copy. It talks to Chrome with the DevTools protocol directly, so there is nothing to install.

import { execFile, spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

const ROOT = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const WEB = path.join(ROOT, 'web');
// GitHub Pages serves a project from a folder and not from the root of the site.
const FOLDER = '/some-folder/';
const EXE = process.platform === 'win32' ? '.exe' : '';
const CLI = path.join(ROOT, 'target', 'release', 'cs2demo' + EXE);
const CHROME = process.env.CHROME ?? {
  win32: 'C:/Program Files/Google/Chrome/Application/chrome.exe',
  darwin: '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
}[process.platform] ?? 'google-chrome';
const PLAYER = process.env.PLAYER ?? 'zvezda';
console.log(process.env.SITE ?? 'local copy');
const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'check-web-'));
const run = promisify(execFile);
const cli = async (...args) => (await run(CLI, args, { maxBuffer: 1 << 30 })).stdout;
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

// ---- Results ----

let failed = 0;
function check(name, ok, detail = '') {
  if (!ok) failed++;
  console.log(`  ${ok ? 'ok  ' : 'FAIL'} ${name}${detail ? `: ${detail}` : ''}`);
}

// Paths of the values that are not the same. JSON numbers are written with as many
// digits as needed to read back the same float, so equal here means equal bits.
function differences(a, b, at = '', out = { values: 0, bad: [] }) {
  if (a && b && typeof a === 'object' && typeof b === 'object') {
    for (const key of new Set([...Object.keys(a), ...Object.keys(b)])) {
      differences(a[key], b[key], `${at}.${key}`, out);
    }
  } else {
    out.values++;
    if (a !== b) out.bad.push(`${at} ${a} / ${b}`);
  }
  return out;
}

function same(name, browser, native) {
  const { values, bad } = differences(browser, native);
  // Only positions and numbers of a difference, no names: I paste this into my notes.
  check(name, values > 0 && !bad.length, `${values} values, ${bad.length} different ${bad.slice(0, 3)}`);
}

// ---- A small web server, only for this computer ----

const TYPES = { html: 'text/html', js: 'text/javascript', css: 'text/css', json: 'application/json', wasm: 'application/wasm' };
const server = http.createServer((request, response) => {
  const name = decodeURIComponent(new URL(request.url, 'http://x').pathname);
  const file = path.join(WEB, name.slice(FOLDER.length) || 'index.html');
  if (!name.startsWith(FOLDER) || !file.startsWith(WEB) || !fs.existsSync(file)) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { 'content-type': TYPES[path.extname(file).slice(1)] ?? 'text/plain' });
  fs.createReadStream(file).pipe(response);
});
await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
const PAGE = process.env.SITE ?? `http://127.0.0.1:${server.address().port}${FOLDER}`;

// ---- Chrome ----

const chrome = spawn(CHROME, ['--headless=new', '--remote-debugging-port=0', '--no-first-run',
  '--no-default-browser-check', `--user-data-dir=${path.join(temp, 'profile')}`, 'about:blank'],
  { stdio: ['ignore', 'ignore', 'pipe'] });
const address = await new Promise((resolve, reject) => {
  let text = '';
  chrome.stderr.on('data', (data) => {
    text += data;
    const found = text.match(/listening on (ws:\S+)/);
    if (found) resolve(found[1]);
  });
  chrome.on('error', reject);
  chrome.on('exit', () => reject(new Error('Chrome closed: ' + text)));
});

const socket = new WebSocket(address);
await new Promise((resolve, reject) => { socket.onopen = resolve; socket.onerror = reject; });
const waiting = new Map();
const listeners = new Set();
let lastId = 0;
function send(method, params = {}, sessionId) {
  const id = ++lastId;
  socket.send(JSON.stringify({ id, method, params, sessionId }));
  return new Promise((resolve, reject) => waiting.set(id, { resolve, reject, method }));
}
socket.onmessage = ({ data }) => {
  const message = JSON.parse(data);
  if (message.id) {
    const { resolve, reject, method } = waiting.get(message.id);
    waiting.delete(message.id);
    if (message.error) reject(new Error(`${method}: ${message.error.message}`));
    else resolve(message.result);
  } else {
    for (const listener of listeners) listener(message);
  }
};

// A new tab with the page in it. Everything that it and its worker load or print is
// written down.
async function openPage(size, hash = '') {
  const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
  const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
  const sessions = new Set([sessionId]);
  const requests = [];
  const problems = [];
  const watch = (session) => Promise.all([
    send('Network.enable', {}, session),
    send('Runtime.enable', {}, session),
    send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: true, flatten: true }, session),
  ]);
  const listener = async ({ method, params, sessionId: from }) => {
    if (!sessions.has(from)) return;
    if (method === 'Target.attachedToTarget') {
      sessions.add(params.sessionId);
      // The worker waits until I listen to it, so that nothing is missed.
      await watch(params.sessionId);
      await send('Runtime.runIfWaitingForDebugger', {}, params.sessionId);
    }
    if (method === 'Network.requestWillBeSent') requests.push(params.request);
    if (method === 'Network.webSocketCreated') requests.push({ method: 'WebSocket', url: params.url });
    if (method === 'Runtime.exceptionThrown') problems.push(params.exceptionDetails.text);
    if (method === 'Runtime.consoleAPICalled' && params.type === 'error') problems.push('console.error');
  };
  listeners.add(listener);
  await watch(sessionId);
  await send('Page.enable', {}, sessionId);
  await send('DOM.enable', {}, sessionId);
  await send('Emulation.setDeviceMetricsOverride',
    { width: size[0], height: size[1], deviceScaleFactor: 1, mobile: size[0] < 768 }, sessionId);
  await send('Emulation.setTouchEmulationEnabled', { enabled: size[0] < 768 }, sessionId);
  await send('Page.navigate', { url: PAGE + hash }, sessionId);

  const evaluate = async (expression) => {
    const { result, exceptionDetails } = await send('Runtime.evaluate',
      { expression, awaitPromise: true, returnByValue: true }, sessionId);
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
    return result.value;
  };
  const until = async (expression, seconds = 120) => {
    for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(50)) {
      const value = await evaluate(expression);
      if (value) return value;
    }
    throw new Error(`waited too long for ${expression}`);
  };
  await until(`document.readyState === 'complete' && !!document.getElementById('sample')`);
  const close = async () => {
    listeners.delete(listener);
    await send('Target.closeTarget', { targetId });
  };
  return { sessionId, requests, problems, evaluate, until, close };
}

async function chooseFile(page, file) {
  const { root } = await send('DOM.getDocument', {}, page.sessionId);
  const { nodeId } = await send('DOM.querySelector', { nodeId: root.nodeId, selector: '#file' }, page.sessionId);
  await send('DOM.setFileInputFiles', { nodeId, files: [file] }, page.sessionId);
}

async function dropFile(page, file) {
  const at = await page.evaluate(`(() => { const r = document.getElementById('drop').getBoundingClientRect();
    return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`);
  const data = { items: [], files: [file], dragOperationsMask: 1 };
  for (const type of ['dragEnter', 'dragOver', 'drop']) {
    await send('Input.dispatchDragEvent', { type, ...at, data }, page.sessionId);
  }
}

// The most memory that any tab of this Chrome has used so far, in MB.
async function peakOfTabs() {
  if (process.platform !== 'win32') return 'unknown';
  const { processInfo } = await send('SystemInfo.getProcessInfo');
  const ids = processInfo.filter((p) => p.type === 'renderer').map((p) => p.id);
  const { stdout } = await run('powershell', ['-NoProfile', '-Command',
    `(Get-Process -Id ${ids} -ErrorAction SilentlyContinue | Measure-Object PeakWorkingSet64 -Maximum).Maximum / 1MB`]);
  return Math.round(Number(stdout.trim().replace(',', '.')));
}

async function download(page, folder, kind, name) {
  await page.evaluate(`document.querySelector('#downloads [data-kind=${kind}]').click()`);
  const file = path.join(folder, name);
  for (let i = 0; i < 1200 && !fs.existsSync(file); i++) await sleep(50);
  return fs.readFileSync(file, 'utf8');
}

// Everything that the page gets wrong on its own, without a comparison.
async function checkPage(page, size) {
  const wide = await page.evaluate(`document.documentElement.scrollWidth - document.documentElement.clientWidth`);
  check(`fits into ${size[0]} pixels`, wide <= 0, `${wide} too wide`);
  const outside = page.requests.filter((r) => !/^(data|blob):/.test(r.url)
    && (!r.url.startsWith(PAGE) || r.method !== 'GET' || r.hasPostData));
  check('nothing sent anywhere', !outside.length && page.requests.length > 0,
    `${page.requests.length} requests, all of them GET for the files of the page`);
  check('no errors in the console', !page.problems.length, page.problems.join(', '));
}

const DESKTOP = [1280, 900];
const PHONE = [375, 812];

async function checkDemo(key, demo, index) {
  // Half of them on a phone screen, and one by dropping instead of choosing.
  const size = index % 2 ? PHONE : DESKTOP;
  console.log(`${key}, ${size.join('x')}, ${index === 0 ? 'dropped' : 'chosen'}`);
  const folder = path.join(temp, key);
  fs.mkdirSync(folder);

  const side = (s) => cli('usage', demo, '--player', PLAYER, '--json', ...(s ? ['--side', s] : []));
  const heat = async (what) => {
    const file = (await cli('heatmap', demo, '--player', PLAYER, '--json', '--what', what, '--out', folder)).trim();
    return JSON.parse(fs.readFileSync(file, 'utf8'));
  };
  const report = path.join(folder, 'report.html');

  const page = await openPage(size);
  await send('Browser.setDownloadBehavior', { behavior: 'allow', downloadPath: folder });
  await (index === 0 ? dropFile : chooseFile)(page, demo);
  await page.until(`!document.getElementById('pick').hidden || !document.getElementById('problem').hidden`);
  console.log(`       ${await page.evaluate(`document.getElementById('cost').textContent`)}`);
  console.log(`       the whole tab needed at most ${await peakOfTabs()} MB`);
  await page.evaluate(`[...document.querySelectorAll('#players button')].find((b) =>
    b.firstChild.textContent.toLowerCase() === ${JSON.stringify(PLAYER.toLowerCase())}).click()`);
  await page.until(`!!document.querySelector('#report h1')`);
  const data = JSON.parse(await download(page, folder, 'data', 'match.json'));
  const ticks = await download(page, folder, 'ticks', 'ticks.csv');

  // Four at a time, because each of them reads the whole demo.
  const [match, stats, reviews, both] = await Promise.all(
    [cli('match', demo), cli('stats', demo, '--json'), cli('review', '--everyone', demo), side()]);
  const [t, ct, time, kills] = await Promise.all([side('t'), side('ct'), heat('time'), heat('kills')]);
  const [deaths, utility, nativeTicks] = await Promise.all([heat('deaths'), heat('utility'),
    cli('ticks', demo, '--player', PLAYER), cli('report', demo, '--player', PLAYER, '--out', report)]);

  same('match', data.match, JSON.parse(match));
  const [{ file: _, ...nativeStats }] = JSON.parse(stats);
  same('stats of everyone', data.stats, nativeStats);
  same('reviews of everyone', data.reviews, JSON.parse(reviews));
  same('usage', data.usage, { both: JSON.parse(both), t: JSON.parse(t), ct: JSON.parse(ct) });
  same('heatmaps', data.heatmaps, [time, kills, deaths, utility]);
  const [a, b] = [ticks, nativeTicks].map((text) => text.trim().split('\n'));
  const wrong = a.filter((line, i) => line.trim() !== b[i]?.trim()).length;
  check('tick records', a.length > 1000 && a.length === b.length && !wrong, `${a.length - 1} rows, ${wrong} different`);
  // The browser writes HTML a bit differently than I do, so both go through it.
  const equal = await page.evaluate(`new DOMParser().parseFromString(${JSON.stringify(fs.readFileSync(report, 'utf8'))},
    'text/html').querySelector('main').innerHTML.trim() === document.getElementById('report').innerHTML.trim()`);
  check('review on the page', equal);
  await checkPage(page, size);
  await page.close();
}

async function checkSample(size) {
  console.log(`sample, ${size.join('x')}`);
  const page = await openPage(size);
  const start = performance.now();
  await page.evaluate(`document.getElementById('sample').click()`);
  await page.until(`!!document.querySelector('#report h1')`);
  console.log(`       on the screen after ${Math.round(performance.now() - start)} ms`);
  const players = await page.evaluate(`(async () => {
    const titles = new Set();
    for (const b of document.querySelectorAll('#players button')) {
      b.click();
      const name = b.firstChild.textContent;
      while (!document.querySelector('#report h1')?.textContent.startsWith(name + ' ')) await new Promise((r) => setTimeout(r, 5));
      titles.add(name);
    }
    return titles.size;
  })()`);
  check('every player opens', players === 10, `${players}`);
  const parts = await page.evaluate(`['deaths', 'utility', 'heatmaps', 'rounds', 'everyone'].filter((id) => document.getElementById(id)).length`);
  check('all parts are there', parts === 5);
  const direct = await openPage(size, '#sample');
  await direct.until(`!!document.querySelector('#report h1')`);
  check('#sample opens it directly', !direct.problems.length);
  await direct.close();
  check('the parser was not loaded', !page.requests.some((r) => r.url.endsWith('.wasm')));
  await checkPage(page, size);
  await page.close();
}

async function checkBadFiles() {
  console.log('files that are no demos');
  const page = await openPage(DESKTOP);
  for (const [name, bytes] of [['text.dem', 'This is not a demo.'], ['empty.dem', ''], ['header.dem', 'PBDEMS2\0']]) {
    const file = path.join(temp, name);
    fs.writeFileSync(file, bytes);
    await page.evaluate(`document.getElementById('problem').hidden = true`);
    await chooseFile(page, file);
    const text = await page.until(`!document.getElementById('problem').hidden && document.getElementById('problem').textContent`, 20);
    check(name, text.length > 10, text);
  }
  await page.close();
}

try {
  const wanted = process.argv.slice(2);
  let demos = wanted.map((name) => [path.basename(name), name]);
  if (!wanted.length || !wanted.every((name) => name.endsWith('.dem'))) {
    demos = Object.entries(JSON.parse(fs.readFileSync(path.join(ROOT, 'demos.local.json'), 'utf8')))
      .filter(([key]) => !wanted.length || wanted.includes(key));
  }
  if (!demos.length) throw new Error('no such demo');
  await checkSample(DESKTOP);
  await checkSample(PHONE);
  await checkBadFiles();
  for (const [index, [name, demo]] of demos.entries()) await checkDemo(name, path.resolve(ROOT, demo), index);
} catch (error) {
  failed++;
  console.log(`  FAIL ${error.message}`);
}
console.log(failed ? `FAILED, ${failed} checks` : 'PASSED');
socket.close();
const closed = new Promise((resolve) => chrome.on('exit', resolve));
chrome.kill();
await closed;
server.close();
server.closeAllConnections();
// Chrome needs a moment to let go of its files. On Windows it sometimes holds one for longer.
// That says nothing about the page, so it is only a message.
try {
  fs.rmSync(temp, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
} catch {
  console.log(`could not delete ${temp}`);
}
process.exitCode = failed ? 1 : 0;
