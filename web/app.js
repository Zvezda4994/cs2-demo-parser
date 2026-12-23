// The page: takes a file, lets someone pick a player and shows the report.
// The parsing is in the worker. The report is HTML that the Rust code builds, the
// same as for the command line tool, and it escapes all names from the demo.

const $ = (id) => document.getElementById(id);

// The match on the screen: { info, report(player), file(kind, player) }.
let match;
let player;
let worker;
// These go up with every new match and every new player, so that a slow answer can't
// replace a newer one.
let turn = 0;
let pick = 0;

function show(id, text) {
  $(id).hidden = !text;
  if (text) ($(id).querySelector('span') ?? $(id)).textContent = text;
}

// ---- The worker ----

function startWorker(onProgress) {
  // A new one for each demo. That is the only way to get the memory back.
  worker?.terminate();
  worker = new Worker(new URL('worker.js', import.meta.url), { type: 'module' });
  const waiting = new Map();
  let lastId = 0;
  worker.onmessage = ({ data }) => {
    if ('progress' in data) return onProgress(data.progress);
    const { resolve, reject } = waiting.get(data.id);
    waiting.delete(data.id);
    if (data.error) reject(new Error(data.error));
    else resolve(data.result);
  };
  worker.onerror = (event) => {
    event.preventDefault();
    for (const { reject } of waiting.values()) reject(new Error('The parser could not start.'));
    waiting.clear();
  };
  return (action, options) => new Promise((resolve, reject) => {
    const id = ++lastId;
    waiting.set(id, { resolve, reject });
    worker.postMessage({ id, action, ...options });
  });
}

async function openDemo(file) {
  await open(`Reading ${file.name}`, async () => {
    const progress = $('status').querySelector('progress');
    progress.value = 0;
    progress.hidden = false;
    const ask = startWorker((done) => { progress.value = done; });
    const start = performance.now();
    const info = await ask('parse', { file });
    info.seconds = (performance.now() - start) / 1000;
    return {
      info,
      report: (player) => ask('report', { player }),
      file: (kind, player) => ask(kind, { player, every: 1 }),
    };
  });
}

// ---- The sample ----

async function get(name) {
  const answer = await fetch(new URL(`sample/${name}`, import.meta.url));
  if (!answer.ok) throw new Error(`Could not load the sample (${answer.status}).`);
  return answer;
}

async function openSample() {
  worker?.terminate();
  await open('Loading the sample', async () => {
    $('status').querySelector('progress').hidden = true;
    return {
      info: await (await get('match.json')).json(),
      report: async (player) => (await get(`${player}.html`)).text(),
    };
  });
}

// ---- What both have in common ----

async function open(message, load) {
  const mine = ++turn;
  pick++;
  match = undefined;
  player = undefined;
  $('report').replaceChildren();
  for (const id of ['pick', 'downloads', 'problem']) $(id).hidden = true;
  show('status', message);
  try {
    const loaded = await load();
    if (mine !== turn) return;
    match = loaded;
    showPlayers();
    // My own name from last time, or else the player that the sample starts with.
    const { players, start } = match.info;
    const known = players.find((p) => p.name === remembered()) ?? players.find((p) => p.id === start);
    if (known) await showReport(known.id);
  } catch (error) {
    if (mine === turn) show('problem', error.message);
  } finally {
    if (mine === turn) show('status', '');
  }
}

function showPlayers() {
  const { map, rounds, warning, players, seconds, memory } = match.info;
  $('match').textContent = `${map || 'Unknown map'}, ${rounds} rounds`;
  show('cost', memory && `Parsed in ${seconds.toFixed(1)} s with ${Math.round(memory / 2 ** 20)} MB of memory.`);
  show('warning', warning && `The file is damaged, so this only covers the part before that: ${warning}`);
  if (!players.length) throw new Error('There are no rounds with players in this demo.');
  // The two teams one after the other. They are sorted by damage already.
  const sorted = ['T', 'CT', null].flatMap((side) =>
    players.filter((p) => p.first_side === side));
  $('players').replaceChildren(...sorted.map((p) => {
    const button = document.createElement('button');
    button.type = 'button';
    button.dataset.player = p.id;
    button.ariaPressed = 'false';
    const small = document.createElement('small');
    small.textContent = `${p.kills} K, ${p.deaths} D, started ${p.first_side ?? 'later'}`;
    button.append(p.name || '(no name)', small);
    return button;
  }));
  $('pick').hidden = false;
}

async function showReport(id) {
  const mine = ++pick;
  player = id;
  for (const b of $('players').children) b.ariaPressed = String(Number(b.dataset.player) === id);
  const html = await match.report(id);
  if (mine !== pick) return;
  $('report').innerHTML = html;
  $('downloads').hidden = !match.file;
}

// Only on this device. It fails if the browser blocks storage, which is fine.
function remembered() {
  try { return localStorage.getItem('player'); } catch { return null; }
}
function remember(name) {
  try { localStorage.setItem('player', name); } catch { /* see above */ }
}

$('players').addEventListener('click', async (event) => {
  const button = event.target.closest('button');
  if (!button) return;
  const id = Number(button.dataset.player);
  if (match.file) remember(match.info.players.find((p) => p.id === id).name);
  try {
    await showReport(id);
    show('problem', '');
  } catch (error) {
    show('problem', error.message);
  }
});

$('downloads').addEventListener('click', async (event) => {
  const kind = event.target.dataset.kind;
  if (!kind) return;
  event.target.disabled = true;
  try {
    const text = await match.file(kind, player);
    const link = document.createElement('a');
    link.href = URL.createObjectURL(new Blob([text]));
    link.download = kind === 'ticks' ? 'ticks.csv' : 'match.json';
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
  } catch (error) {
    show('problem', error.message);
  }
  event.target.disabled = false;
});

$('sample').addEventListener('click', openSample);
$('file').addEventListener('change', (event) => {
  const [file] = event.target.files;
  // So that choosing the same file again counts as a change.
  event.target.value = '';
  if (file) openDemo(file);
});

// So that I can link to the sample.
if (location.hash === '#sample') openSample();

// Dropping works on the whole page. Without this, the browser would open the file.
addEventListener('dragover', (event) => {
  event.preventDefault();
  $('drop').classList.add('over');
});
addEventListener('dragleave', (event) => {
  if (!event.relatedTarget) $('drop').classList.remove('over');
});
addEventListener('drop', (event) => {
  event.preventDefault();
  $('drop').classList.remove('over');
  const [file] = event.dataTransfer.files;
  if (file) openDemo(file);
});
