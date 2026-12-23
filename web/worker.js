// Parses demos away from the page, so that the page stays usable meanwhile.
import { DemoParser } from './parser.js';

let parser;

const actions = {
  async parse({ file }) {
    const wasm = await fetch(new URL('cs2demo.wasm', import.meta.url));
    if (!wasm.ok) throw new Error(`Could not load the parser (${wasm.status}).`);
    parser = await DemoParser.load(await wasm.arrayBuffer());
    let last = 0;
    const match = await parser.parse(file, (done) => {
      // One message per percent is enough.
      if (done - last < 0.01 && done < 1) return;
      last = done;
      postMessage({ progress: done });
    });
    return { ...match, memory: parser.memory };
  },
  report: ({ player }) => parser.report(player),
  data: ({ player }) => parser.data(player),
  ticks: ({ player, every }) => parser.ticks(player, every),
};

onmessage = async ({ data: { id, action, ...options } }) => {
  try {
    postMessage({ id, result: await actions[action](options) });
  } catch (error) {
    // A RuntimeError comes from inside the module, for example when the browser has
    // no memory left. Its own message is only "unreachable".
    const broken = error instanceof WebAssembly.RuntimeError || error instanceof RangeError;
    postMessage({ id, error: broken
      ? 'The parser stopped. Most likely the browser ran out of memory.'
      : error.message });
  }
};
