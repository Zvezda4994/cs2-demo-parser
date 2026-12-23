// Talks to the WebAssembly module. The functions it calls are explained in
// crates/web/src/lib.rs. The worker uses this, and so does scripts/check_web.mjs.

// How much of the file is in memory at a time.
const PIECE = 4 * 1024 * 1024;

export class DemoParser {
  static async load(wasm) {
    const { instance } = await WebAssembly.instantiate(wasm, {});
    return new DemoParser(instance.exports);
  }

  constructor(exports) {
    this.wasm = exports;
  }

  // Bytes that the module has asked for so far. It can't give any back, so this is
  // also the most that it ever needed.
  get memory() {
    return this.wasm.memory.buffer.byteLength;
  }

  // The text that the last call left behind.
  output() {
    const start = this.wasm.output();
    const bytes = new Uint8Array(this.wasm.memory.buffer, start, this.wasm.output_size());
    return new TextDecoder().decode(bytes);
  }

  // Reads a File piece by piece and returns the map and the players.
  async parse(file, onProgress = () => {}) {
    for (let start = 0; start < file.size; start += PIECE) {
      const piece = new Uint8Array(await file.slice(start, start + PIECE).arrayBuffer());
      const at = this.wasm.input(piece.length);
      // Has to be a new view each time: when the memory grows, old ones are dead.
      new Uint8Array(this.wasm.memory.buffer, at, piece.length).set(piece);
      const more = this.wasm.push(piece.length);
      onProgress(Math.min(start + PIECE, file.size) / file.size);
      if (!more) break;
    }
    if (!this.wasm.finish()) throw new Error(this.output());
    return JSON.parse(this.output());
  }

  // HTML with the review of one player.
  report(player) {
    return this.text(this.wasm.report(player));
  }

  // What the command line tool prints as JSON.
  data(player) {
    return this.text(this.wasm.data(player));
  }

  // The tick records as CSV.
  ticks(player, every) {
    return this.text(this.wasm.ticks(player, every));
  }

  text(found) {
    if (!found) throw new Error('There is no such player.');
    return this.output();
  }
}
