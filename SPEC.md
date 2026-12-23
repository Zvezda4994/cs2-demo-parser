# Spec

This is my description of what the project does, how a CS2 demo file is laid
out, and how the code is split up. I wrote the format part down before the code
so that I had something to check the code against.

## Goal

1. Read a Counter-Strike 2 `.dem` file without using an existing parser.
2. Keep a per-tick record of every player: position, view angle, velocity,
   health, armor, weapon, utility and money.
3. Use that record to review one player's deaths and find the mistakes that cost
   the most over many matches.

Not goals: a GUI, live game data, CS:GO (Source 1) demos, or anything that runs
while the game is running.

## Layers

```
.dem bytes
   |
   v
crates/parser      frames, bits, protobuf, string tables, send tables, entities
   |               knows the file format, knows nothing about Counter-Strike rules
   v
crates/analysis    match model, stats, review rules
   |               knows Counter-Strike, never touches bytes
   v
crates/output      HTML report, JSON, CSV. No files, no threads
   |
   +--> crates/cli   arguments, files, threads, text output
   +--> crates/web   the same for the browser, as WebAssembly, used by web/
```

The parser calls a `Visitor` as it goes. The analysis crate implements the
visitor and copies what it needs into plain structs (`Match`). All stats and
review rules work on `Match`, so they can be tested with a hand-written `Match`
and no demo file.

## File layout

### File header, 16 bytes

| Bytes | Meaning                                       |
|-------|-----------------------------------------------|
| 0-7   | `PBDEMS2\0`                                   |
| 8-11  | offset of the file info frame, little endian  |
| 12-15 | offset of the spawn groups frame              |

### Frames

After the header the file is a list of frames until `DEM_Stop` or the end:

| Field   | Encoding | Notes                                             |
|---------|----------|---------------------------------------------------|
| command | varint   | bit 64 set means the body is snappy compressed    |
| tick    | varint   | `0xFFFFFFFF` (-1) before the match starts         |
| size    | varint   | length of the body in bytes                       |
| body    | bytes    | one protobuf message, chosen by the command       |

The commands I use:

| Id | Name         | Use                                                    |
|----|--------------|--------------------------------------------------------|
| 1  | FileHeader   | map, server, build number                              |
| 2  | FileInfo     | length of the match                                    |
| 4  | SendTables   | the schema of every entity                             |
| 5  | ClassInfo    | class id to class name                                 |
| 7  | Packet       | the net messages of one tick                           |
| 8  | SignonPacket | same as Packet, sent before the match                  |
| 13 | FullPacket   | a full snapshot of string tables and entities          |

### Packets

A packet body is a bit stream of messages. Each one is: message id as a
`ubitvar`, size as a varint, then that many bytes of protobuf. They are not byte
aligned, because the id takes 6, 10, 14 or 34 bits.

### Bit reading

Bits come from the lowest bit of each byte first.

- `varint`: 7 bits per byte, top bit means "more". Signed values are zigzag.
- `ubitvar`: 6 bits. The low 4 are data. The next 2 say if 0, 4, 8 or 28 more
  bits follow.
- `ubitvar_fp`: used inside field paths. Up to 4 flag bits choose a width of 2,
  4, 10, 17 or 31.
- `coord`: integer flag, fraction flag, sign, 14 bit integer, 5 bit fraction.
- `angle(n)`: n bits scaled to 360 degrees.

### String tables

Named lists of (key, bytes). `CreateStringTable` makes one and
`UpdateStringTable` changes some entries. Entries are delta coded: an index that
is usually "previous + 1", a key that can reuse a prefix from the last 32 keys,
and an optional value that can be snappy compressed.

I use two tables: `instancebaseline` (default state for each entity class) and
`userinfo` (player names and Steam IDs).

### Send tables

One message has every serializer (think struct) and every field in it, with all
names stored once in a symbol list. A field has a type name such as
`CNetworkUtlVectorBase< CHandle< CBasePlayerWeapon > >`, an optional encoder
name, bit count, range and flags. From those I choose a decoder. Fields come in
five shapes:

| Shape          | Example             | Value at the field itself | Children            |
|----------------|---------------------|---------------------------|---------------------|
| Simple         | `int32`             | the value                 | none                |
| Fixed array    | `float32[4]`        | none                      | index               |
| Fixed table    | `CBodyComponent`    | 1 bit: present or not     | field of the struct |
| Variable array | `CUtlVector< int >` | length                    | index               |
| Variable table | vector of structs   | length                    | index, then field   |

Some things here are not visible from the type name. I found them because the bits
of an update did not add up, or the values were nonsense:

- Encoder `fixed8` is 8 plain bits, signed if the type is `int8`.
- A field also names the function that writes it. `minusone` sends value + 1, so that
  -1 is short (`m_iClip1` for example). The simulation time functions send a number
  of ticks instead of a float.
- A fixed table can hold different types (`m_pGameRules` does). Then the present bit
  is followed by a `ubitvar`: 0 is the declared type, n is alternative n - 1.

### Field paths

An entity update does not send field names. It sends a list of paths into the
tree of serializers, for example `[3, 0, 2]`, followed by the values in the same
order. Each path is coded as an operation on the previous path (add one to the
last index, push a level, pop a level and so on). There are 40 operations, coded
with a Huffman tree built from fixed weights.

### Entities

`PacketEntities` has a list of changes. Each one has an index delta and a 2 bit
command: update, leave, create or delete. Create sends a class id and serial
number, starts from the class baseline, and then applies an update.

### Game events

`Source1LegacyGameEventList` describes each event type (id, name, key names and
types). `Source1LegacyGameEvent` has an id and the values.

### Coordinates

A player position is split into a cell and an offset so that it stays precise:
`position = cell * 512 - 16384 + offset`.

## Match model

`Match` has: metadata, players, rounds, kills, damage, shots, grenades, blinds,
bomb events, and for each player an array of `PlayerTick` records.

## Accuracy

I compare against `demoparser2` with `scripts/compare_oracle.py`. A milestone in
the parser is done when that script passes on the development demos. One demo is
held out and only run once the parser is finished.

## Error handling

Any input must give a result or an `Err`. No panics, no unbounded allocation
from a size that the file claims, no unsafe code. If a demo is damaged in the middle,
the match up to there is kept and the error is printed as a warning.

Two kinds of checks:

- Sizes: a size from the file is compared with the bytes that are left before I
  allocate. Where a few bytes of input can legally mean a lot of memory (snappy, "element
  16000 of this list", many empty packets) there is a fixed limit, 20 to 100 times
  above what my demos have.
- Values: a tick has to be between -1 and 2^24, and there have to be 10 to 1000 ticks
  per second. The fuzz test showed that without this, sums in the analysis overflow.

`crates/analysis/tests/fuzz.rs` takes a demo apart, damages one layer, packs it again
with correct sizes and runs everything on it. Damage to the raw file is tested too, but
that mostly ends at the snappy check.
