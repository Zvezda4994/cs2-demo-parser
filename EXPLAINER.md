# How it works

This goes through the project from the first byte to the review, with the reason for
each part, and ends with questions I expect in an interview. The exact layouts are in
[SPEC.md](SPEC.md), the choices in [DECISIONS.md](DECISIONS.md) and the measurements in
[RESULTS.md](RESULTS.md).

## The short version

A CS2 demo is a recording of the network traffic from the server. It has no list of
kills or positions, only changes: "field 214 of entity 73 is now 41". To get anything
out of it I have to do what the game client does, which is to keep a copy of the world
and apply every change. After each tick I copy what I care about into plain structs.
Stats and the review only work on those structs.

```
file -> frames -> packets -> messages -> string tables ---+
                                      -> send tables ------+-> entities -> Match -> stats
                                      -> game events ----------------------^     -> review
```

## Where my knowledge of the format comes from

Valve does not document the format. Three sources:

- The protobuf definitions are in the public SteamDatabase repository. They describe
  the messages, but not the bit streams inside some of their `bytes` fields.
- The bit streams were worked out by other people over the years, first for Dota 2,
  which uses the same engine. The names, the order and the weights of the 40 field path
  operations, the tie break of the Huffman tree, the rules for quantized floats and the list of struct types that are sent
  like pointers are such public knowledge. I did not discover them. They are constants
  of the protocol, so every parser has the same ones. The code around them is my own.
- Some details I found because the numbers did not add up: `fixed8`, `minusone`, the
  simulation time and fields that can hold different types.

## Parser

### Frames (`frame.rs`)

After 16 bytes of header, the file is a list of frames: command, tick, size, body. The
first three are varints: 7 bits of the number per byte, and the top bit says that
another byte follows. 300 is `AC 02`. Small numbers take one byte.

If bit 64 is set in the command, the body is compressed with snappy. Snappy stores the
unpacked size at the start. I check it against a limit of 16 MB before I unpack, because
a broken file could claim 4 GB.

### Bits (`bits.rs`)

Inside a packet nothing is aligned to bytes. A bool takes one bit, so everything after
it is shifted. My reader has a slice and a position in bits. To read, it loads 8 bytes
from the current byte as one little endian number, shifts away the bits that are used
already and masks the rest. One load gets up to 57 bits, so there is no loop over bits.
Near the end of the data it copies what is left into a buffer of zeros instead.

Every read checks that enough bits are left. That one check in `skip` is why a cut-off
file gives an error and not a panic.

### String tables (`string_table.rs`)

Lists of name and data that the server keeps the same on all clients. I need two:
`userinfo` (player names) and `instancebaseline` (what a new entity of each class looks
like). They are compact: an index is usually "the one after the last", and a key can say
"the first 5 letters of the key 3 back, then this".

### Send tables (`schema.rs`)

One message at the start describes every class: field names, type names, bit counts and
encoders. This is why a parser doesn't break with each update of the game: field 214 can
become field 215, but the demo says so itself.

I read each type name once and turn it into a `Decoder`, a small enum such as
`Unsigned`, `Vec3` or `AnglePitchYaw(bits)`. After that no strings are looked at. Doing
the string work once and not for every value is the reason for having the step.

### Field paths (`fieldpath.rs`)

This is the part I find the most interesting. An entity update has to say which fields
changed. Fields are nested, so the address is a path: `[3, 0, 2]` is field 3, child 0,
child 2. Sending whole paths would take more room than the values.

Instead each path is an edit of the one before. Changed fields are often neighbours, so
"add 1 to the last number" is the most common edit. The edits are Huffman coded: common
ones get short codes. "Add 1" takes one bit and "no more paths" takes two.

The code is built like in a textbook: put all operations in a heap, join the two lightest,
put the sum back, repeat. The tie break matters. Several operations have the same weight,
and if I join them in another order than the game does, I get a valid tree with the wrong
codes. When two weights are equal, the node that was made later goes first.

At first I walked the tree bit by bit. Now a table with 2048 entries is indexed by the
next 11 bits and gives the operation and its length at once. Rare codes that are longer
still walk the tree.

### Entities (`entity.rs`)

Each message has a list of changes: an index (as the distance from the last one) and two
bits for update, leave, create or delete.

- Create: copy the baseline of the class, then apply the values that are different.
- Update: read all paths, then one value for each path in the same order.
- Delete: free the slot.

Indexes get used again. A reference from one entity to another is therefore a handle with
the index and a serial number, and I check both. Without that, a player's "current weapon"
could be a grenade that got the slot of a dropped rifle.

There are no markers between values. If one field is read with the wrong size, everything
after it is garbage. That is bad for debugging but it gives a strong test: at the end of
every update all bits have to be used up. A wrong decoder almost never ends in the right
place by luck. This check found most of my mistakes before I compared any values.

### Events (`event.rs`)

`player_death`, `player_hurt` and so on. The demo lists the types first, then each event
is an id and its values. Events can come before the entity update of the same tick, so I
hold them back until the entities are done. Otherwise the position of a kill would
sometimes be from one tick earlier.

### Input I can't trust

`unsafe` is forbidden in the whole workspace, and the lints reject `unwrap`, `expect` and
`panic!` outside of tests. That still leaves overflow, indexing and memory. The rule for
memory: never allocate because the file says so. A path of a few bits can say "element
16000 of this list", so I count the nodes and stop at a limit.

If a demo is damaged in the middle, the match up to there is kept.

## Analysis

### Collecting (`collect.rs`)

The parser calls a `Visitor`. This one copies what I need into `Match`: rounds, kills,
damage, shots, grenades, blinds, bomb events, and one `PlayerTick` for every living player
in every tick.

Two things were less obvious than I expected:

- Position is a cell and an offset inside the cell, because one float would not be precise
  enough on a large map: `cell * 512 - 16384 + offset`.
- I found no field with the velocity of a player in the demo. I take the difference between two
  positions. At the start of a round everyone is teleported to the spawn, which would look
  like 100,000 units per second, so there it is 0.

Because the rest only sees `Match`, a test can build one by hand: "two against two, player
0 dies at 30 s, 1500 units away from his teammate".

### Stats (`stats.rs`)

- ADR: damage per round, where damage is the health that was really lost. A 111 damage
  headshot on someone with 20 health is 20.
- KAST: share of rounds with a kill, an assist, survival or a traded death.
- Trade: the killer dies to a teammate of the victim within 5 seconds.
- Opening duel: the first kill of a round.
- Clutch: the last one alive against at least one enemy.

### Review (`review/`)

For every death there is a `DeathContext` with the state just before it. Each rule is a
function that takes it and returns a flag or nothing. The limits are constants at the top
of `rules.rs`.

| Rule | Fires when | Confidence |
| --- | --- | --- |
| Untraded death | teammates were alive and none killed the killer within 5 s | high |
| Too far from teammates | nearest teammate over 1000 units away | medium on T, low on CT |
| Peeked while flashed | still blind for 0.5 s or more at the death, and moved 32 units towards the killer since the flash | medium |
| Shot while moving | in the last 3 s, half of the shots or more had at least half of their inaccuracy from moving. Not under 300 units, not for SMGs | high, medium with pistols |
| Unused utility | died with 2 or more grenades after 20 s | medium |
| Poor buy | a full buy while the team saves, a save while the team buys, a rifle without armor although there was money, or almost no grenades with money for two buys | medium, high for the armor |
| Repeeked the same angle | contact, break, moved away, back to the same spot and angle | medium |

A flag has the values it is based on, a console command to watch it and a suggestion. It
does not say that the suggestion would have won the round. I can't know that from a demo.

High confidence means that the values are facts. An untraded death is a fact. Whose fault
it was is not, and each rule prints what it can't know.

### Cost (`winprob.rs`) and ranking (`ranking.rs`)

Counting flags would treat a death in a 5v1 like one in a 2v2. So each death gets a cost:
how much my team's chance to win the round went down. The chance comes from a formula with
two numbers that I fitted to my demos:

```
odds of T = (T alive / CT alive) ^ 3.6, times 1.2 if the bomb is planted
```

From 5v5 to 4v5: the odds are 0.8^3.6 = 0.45, a chance of 31%, so that death cost 19%. From
2v2 to 1v2 it is 0.5^3.6 = 0.08, a chance of 8%, so it cost 42%.

A mistake's score is the cost of its deaths times 1.0, 0.7 or 0.4 for the confidence. I
also print how often everyone else in the same matches has the flag. That is the most
useful number: 82% of my deaths that could have been traded were not (41 of 50), but for
everyone else it is 80% (482 of 605).

Each rate is a share of the deaths that its rule can judge. Nobody can trade the last one
alive, so those deaths are not in the base of "untraded". At first they were, and since I
am the last one alive more often than the others, it made me look better than them.

## The web page

```
page (app.js) --File--> worker (worker.js, parser.js) --4 MB pieces--> WebAssembly (crates/web)
     ^                                                                        |
     +------------------------- HTML of the report ---------------------------+
```

**Worker.** Parsing takes seconds. On the page itself nothing would react meanwhile, so it
runs in a worker. The page sends the `File`, which is only a handle, and the worker reads it
in pieces of 4 MB.

**Memory.** `DemoStream` keeps at most one unfinished frame, so the file is never in memory
as a whole. What stays are the tick records. WebAssembly memory can grow but not shrink, so
its size at the end is also its peak, and each demo gets a new worker.

**The border between JavaScript and Rust.** Functions can only pass numbers. Rust makes a
buffer and returns its address, JavaScript writes the piece there and calls `push`. Text goes
the other way in the same manner. When the memory grows, all JavaScript views of it become
invalid, so a new one is made each time.

**Output.** Rust builds the HTML of the report, the same as for the command line tool, and
the page inserts it. Names are escaped in Rust.

## Testing

1. Unit tests for the small parts: bit reader, quantized floats, type names, every rule.
2. `crates/testdemo` writes demo files with made-up matches. I can't commit real demos
   because they have other people's names in them, and CI needs something to run on. The
   weakness: I wrote both the writer and the reader, so an error in my understanding is in
   both.
3. That is what the oracle is for. `scripts/compare_oracle.py` compares every field, event
   and tick value with `demoparser2`, another parser. For damage the scoreboard in the demo
   is the oracle.
4. One demo was held back until the rules were done. The parser had no difference in 4.3
   million field values. One review value differed, and that was a mistake in my script.
5. Fuzz tests damage one layer at a time. If I only flip bytes in the file, snappy notices
   and nothing behind it gets tested. So I unpack, damage, and pack again with correct
   sizes. This found five bugs, among them
   an overflow when a damaged position ended up in a heatmap. The fifth one was found by CI,
   which uses new seeds every time: a flash with an impossible length. I had missed it
   because my long runs were release builds, and those don't check for overflow. Next to
   it I found a sixth one of the same kind by reading the code.

## Questions I expect

**Why write a parser when there are good ones?**
To learn how it works. For only the stats I would use an existing one, and `demoparser2` is
faster than mine if you want a few columns.

**Why Rust?**
A demo has 300 MB and tens of millions of values to decode, and the input can't be trusted.
I wanted something fast where an out of bounds read is an error and not a security hole.

**What was the hardest part?**
Field decoding, because one wrong size breaks everything after it, and the error shows up
far from the cause. What helped was the check that all bits are used, plus an error that
names the class, the path and the field.

**How do you know that it is correct?**
Not from my own tests alone. Three checks don't depend on me: the bits have to add up, the
values have to match another parser, and the totals have to match the scoreboard. And there
is a demo from another map that I didn't use during development.

**Can the oracle be wrong?**
Yes. It returns one event twice and no rows for another. I kept my output, wrote down why,
and made the script accept exactly these two cases and nothing else.

**What happens with a broken file?**
An error with the tick, and the match up to there. Never a panic, as far as the fuzz tests
can tell. They can't prove it.

**How would you make it faster?**
Full packets are snapshots of the whole state, so each thread could start at a different
one. I left it out because it needs a second way to build the state, and it takes under two
seconds per match. Most of the time goes into decoding values and writing tick records.

**Tell me about an optimization that didn't work.**
I made the error type of the bit reader one byte, because small results should be cheaper to
return. It was 11% slower. I don't know why, so I took it out and wrote it down.

**Why a visitor and not an iterator or a list of events?**
The state changes with every packet, so a list would need copies of it. With a visitor the
caller looks at the current state and copies only what it needs. The downside is that the
caller has to keep its own state between calls.

**Why a tree for the values of an entity, not a hash map?**
Paths are small numbers from 0 up, so a list per level is direct indexing. A hash map would
hash a path for each of the millions of values.

**Where does the 1000 units come from?**
From my data: with a teammate within 450 units 39% of deaths were traded (62 of 157), up
to 1000 units 18% (34 of 184), beyond that 6% (10 of 157). The held-out match on another
map gave 36, 13 and 7% (14 of 39, 8 of 63, 4 of 55). The other limits
are my judgement, and the docs say which are which.

**Isn't that correlation?**
Yes. Players who are far away may be in worse situations anyway. That is why the flag says
"consider" and not "this was wrong".

**How good is the win model?**
Not very. Two numbers from 618 situations in three matches. Log loss is 0.55 on the held-out
match, 0.69 would be guessing. It is only there to rank mistakes.

**What would you do with more time?**
More demos first: four matches are too few to see if my habits change. Then map geometry, so
that "too far" and "repeek" know about walls. Then check if the flagged habits go together
with lost rounds.

**Tell me about a bug you found late.**
The review said "64 deaths" next to rates out of 63. Both numbers were right for different
things, but following it up showed that two rules had the wrong base and that players who
disconnect before a round were counted as dead in it. My oracle script compared which deaths
were flagged and never the rates, so it could not see it. Now it does.

**Why WebAssembly and not a server?**
A server would have to receive 300 MB per match and cost money. This way it is only static
files, and nobody has to trust me with their demo.

**How do you know that the browser gives the same result?**
A script drives a real Chrome, uses the page like a person would and compares the downloads
with the command line tool, including every tick record of one player. It found that `powf` and
`atan2` are rounded differently on the two platforms.

**Why is it slower than the native program?**
About 3 seconds instead of 1.7. I did not look into the reasons. Memory checks and the
missing CPU specific instructions are my guess, but I have not measured it.

**What are you least happy with?**
The repeek rule. The demo only updates who has spotted whom about twice a second, so the rule
misses many repeeks. And three of my four demos are the same map.
