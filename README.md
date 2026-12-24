# CS2 demo parser and match review

I wrote this to find out what goes wrong in my own Counter-Strike 2 matches. It
reads a `.dem` file from the first byte (no existing parser library), rebuilds the
match, and tells me for each of my deaths what happened before it and which of my
rules it breaks.

It also runs in the browser: https://zvezda4994.github.io/cs2-demo-parser/
([sample match](https://zvezda4994.github.io/cs2-demo-parser/#sample), if you have no demo). The demo is read on your own
computer and is not uploaded.

- `crates/parser`: the file format. Frames, bit reader, string tables, send tables,
  field paths, entities, game events.
- `crates/analysis`: knows Counter-Strike. Rounds, kills, economy, a record for every
  player and tick, stats, the review rules.
- `crates/output`: turns a match into HTML, JSON and CSV.
- `crates/cli`: the program. Only this one touches files and starts threads.
- `crates/web` and `web/`: the same thing as a web page, see below.
- `crates/testdemo`: writes small made-up demos for the tests.

How the format works is in [SPEC.md](SPEC.md), what I decided and why in
[DECISIONS.md](DECISIONS.md), and how well it does in [RESULTS.md](RESULTS.md).
[EXPLAINER.md](EXPLAINER.md) goes through all parts and the reasons for them.

## Building

```
cargo build --release
```

Needs Rust 1.85 or newer. There is no other dependency, `protoc` is not needed.

I build on Windows with the GNU toolchain (`x86_64-pc-windows-gnu`). It needs a
`dlltool`. If the build stops with "dlltool not found", either install MinGW, or
add the `llvm-tools` component with rustup, copy its `llvm-ar.exe` to a file named
`llvm-dlltool.exe` and point to it in `.cargo/config.toml`:

```
[target.x86_64-pc-windows-gnu]
rustflags = ["-Cdlltool=C:/path/to/llvm-dlltool.exe"]
```

With the MSVC toolchain or on Linux none of that is needed.

## Using it

```
cs2demo info match.dem                       header, players, length
cs2demo match match.dem                      the whole match as JSON
cs2demo match match.dem --player zvezda      only what involves one player
cs2demo stats *.dem --player zvezda          K/D, ADR, KAST, opening duels, trades, clutches
cs2demo review *.dem --player zvezda         my deaths, with flags, and my worst habits
cs2demo usage *.dem --player zvezda          grenades and positions, next to everyone else
cs2demo heatmap *.dem --what deaths          SVG pictures per map, in the folder out
cs2demo report match.dem --player zvezda     a web page with everything about one match
cs2demo ticks match.dem --player zvezda      every tick as CSV
cs2demo events match.dem                     raw game events
cs2demo props match.dem CCSPlayerPawn.m_iHealth    raw entity fields
```

`stats` and `review` take several demos, a folder, or a pattern such as `*.dem`.
They print text, or JSON with `--json`. Names are matched without
looking at upper and lower case, and a Steam ID works too.

Each flag in the review has the values it is based on and a `demo_gototick` command
to paste into the console while the demo is playing.

## The web page

`web/` is a page that does the same in the browser. Drop a demo on it, pick a player,
and it shows the death review, utility, heatmaps and a timeline of every round. The
parser and the analysis are compiled to WebAssembly and run in a Web Worker. The demo
is read on the device and is not uploaded. There is a sample match without names to
look at first; `#sample` at the end of the address opens it directly.

To try it on your own computer:

```
rustup target add wasm32-unknown-unknown
python scripts/build_web.py
python -m http.server --bind 127.0.0.1 --directory web 8000
```

and open http://127.0.0.1:8000. Opening `index.html` from the disk does not work,
because browsers don't start workers from there. On Windows with the GNU toolchain the
build looks for the `dlltool` from above under the name `.cargo/dlltool.exe`.

It is only static files, so GitHub Pages hosts it for free. Every push to main builds and
publishes it (`.github/workflows/pages.yml`). In a fork, Pages has to be set to "GitHub
Actions" once in the settings of the repository. `scripts/check_web.mjs` can also check the
published page, with `SITE` set to its address.

The sample comes from `cs2demo sample match.dem`. It has to be written again when the
report changes.

## What the review is not

The rules are simple and only see what is in the demo. A flag means "look at this
again", not "this was wrong". Every rule has a confidence level and says what it
can't know.

## Testing

```
cargo test --workspace
```

needs no demo. The comparison with [demoparser2](https://pypi.org/project/demoparser2/),
which I only use to check my output, needs real demos:

```
pip install -r scripts/requirements.txt
python scripts/compare_oracle.py match.dem
```

The web page is checked in a real Chrome against the command line tool, down to every
tick record (needs Node 22, `cargo build --release` and the web build):

```
node scripts/check_web.mjs match.dem
```

Demos are not in this repository, because they contain the names and Steam IDs of
other people.

## Where things come from

The files in `proto/` are from
[SteamDatabase/Protobufs](https://github.com/SteamDatabase/Protobufs). Valve does not
document the bit streams. Constants of the protocol, such as the weights of the field
path operations, are public knowledge from the people who worked it out before me. No
code is copied from another parser. EXPLAINER.md has more about this.
