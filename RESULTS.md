# Results

I had four demos: three on Mirage that I developed on (dev1 to dev3) and one on
Overpass that I kept back (holdout). They are all matchmaking demos of recent builds,
so this says nothing about older builds or tournament demos.

## The held-out demo

I ran it once with commit `af6ee61`, after all rules and thresholds were fixed. What
I had seen of it before: when I set up the oracle on the first day I printed the map,
the build and the number of kills and rounds for all four files.

| compared with demoparser2 | values | different |
| --- | ---: | ---: |
| entity fields (every 16th tick) | 4,275,040 | 0 |
| values in game events | 92,993 | 0 |
| number of events by type | 14,923 | 0, see below |
| rounds and economy | 744 | 0 |
| shots | 2,731 | 0 |
| tick records (every 16th tick) | 1,682,725 | 0 |
| stats against the in-game scoreboard | 60 | 0 |
| stats against a second implementation | 80 | 0 |
| review rules, worked out again | 880 | **1** |

So the parser needed no change for a map it had never seen. The comparison as a whole
**failed on the first run** because of one death where the oracle side said "died with
two grenades" and mine said one. The player had thrown a molotov 14 ticks before
dying. demoparser2 keeps the last grenade of a kind in the inventory for a moment
after the throw. My output was right and the script was wrong, so I changed the
script, not the parser: if the count is still the same as right before the throw, one
is taken off. My first try at that was wrong for players with two flashes, which dev2
showed. With the final version all four demos pass.

## All demos

`python scripts/compare_oracle.py dev1 dev2 dev3 holdout --every 16`

| | dev1 | dev2 | dev3 | holdout |
| --- | ---: | ---: | ---: | ---: |
| entity fields | 4,837,800 | 4,886,640 | 5,376,360 | 4,275,040 |
| event values | 163,769 | 107,073 | 115,295 | 92,993 |
| tick values | 1,975,300 | 2,020,000 | 2,100,400 | 1,682,725 |
| different | 0 | 0 | 0 | 0 |

Two differences are known and not counted, because I think the oracle is wrong:

- demoparser2 returns every `round_officially_ended` event twice. The script checks
  that it is exactly that: the same ticks, two of each.
- demoparser2 lists `player_connect` as an event but returns no rows for it.

Where I don't have an oracle: the bits of an entity update have to be used up exactly.
A field that is read with the wrong size makes that fail, and it doesn't fail in any of
the four demos.

## Do the numbers behind the review hold up?

Share of deaths that were traded, by distance to the nearest teammate:

| | under 450 units | 450 to 1000 | over 1000 |
| --- | ---: | ---: | ---: |
| dev, 498 deaths | 39% (62 of 157) | 18% (34 of 184) | 6% (10 of 157) |
| holdout, 157 deaths | 36% (14 of 39) | 13% (8 of 63) | 7% (4 of 55) |

These are deaths in play, to an enemy, with a teammate alive.

The same picture on a different map, so the 1000 unit limit looks reasonable.

The win chance formula is weaker. Its log loss on the holdout (196 situations) is 0.554. A coin flip
has 0.693, and on the demos it was fitted on (618 situations) it had 0.482. T won 16 of 24 rounds on
that map and the formula doesn't know about maps. I only use it to rank mistakes.

## Speed

`cargo run --release -p demo-analysis --example bench -- a.dem b.dem`, median of 7
runs, one thread, i7-12700H, demos of 319 and 299 MB. Each step includes the ones
above it.

| | dev1 | dev2 |
| --- | ---: | ---: |
| frames and decompression | 101 ms | 71 ms |
| entities and events | 1184 ms | 1069 ms |
| the match with all tick records | 1697 ms | 1596 ms |

`review` on all four demos takes 2.8 s, because it works on up to four at a time.
For comparison: demoparser2 gets a few columns for every tick of dev1 in 0.8 s. It
starts at several points of the file at the same time, which I don't.

To find out where the time goes I did one step twice and looked at how much slower it
got. Decoding values was about 640 ms, collecting tick records 610 ms, field paths
390 ms. Copying messages and protobuf were about 40 ms each. What I tried on dev1:

| change | match, before | after | kept |
| --- | ---: | ---: | --- |
| link time optimization, one codegen unit | 2112 ms | 2047 ms | yes |
| look up Huffman codes in a table instead of walking the tree | 2047 ms | 1934 ms | yes |
| reading varints from 8 bytes at once | 1934 ms | 1910 ms | no, close to the noise |
| no hash maps and lists for every player and tick | 1910 ms | 1688 ms | yes |
| shapes of fields in their own list | 1688 ms | 1694 ms | no |
| a one byte error type for the bit reader | 1688 ms | 1876 ms | no, slower |

The last one surprised me. I expected small results to be faster and don't know why
they are not. The next real step would be to start at each full packet with its own
thread. I left that out: it needs a second way to build up the state, and two seconds
are fine for my use.

## In the browser

`node scripts/check_web.mjs` opens the page in Chrome, gives it the demo, picks me and uses
the download buttons. All four demos, two of them on a screen of 375x812:

| compared with the command line tool | values | different |
| --- | ---: | ---: |
| match, stats, reviews of everyone, my usage and heatmaps | 261,535 | 0 |
| my tick records, every tick (rows) | 572,834 | 0 |
| the review on the page (HTML) | 4 pages | 0 |

Before I changed how some floats are calculated, 164 of the review values were different
in the last digit (DECISIONS, 25).

| | dev1 | dev2 | dev3 | holdout |
| --- | ---: | ---: | ---: | ---: |
| file | 304 MB | 285 MB | 298 MB | 264 MB |
| memory of the module, peak | 160 MB | 172 MB | 186 MB | 120 MB |
| whole tab, peak | 232 MB | 263 MB | 266 MB | 213 MB |
| time to parse | 2.9 s | 2.7 s | 2.8 s | 2.5 s |

MB here are 1024 * 1024 bytes. The times vary by about half a second between runs. The
native program needs 1.7 s for dev1 on the same computer, so WebAssembly takes about
twice as long. The module is 584 KB, 212 KB compressed. The tab is measured from outside
and is the highest value of any tab up to then, so it can include the demos before.

I tested the phone layout in Chrome with a small screen, not on a real phone. I
also did not test Safari or Firefox.

## What is not checked

- Repeeking, peeking while flashed, shooting while moving and poor buys have unit
  tests, and I looked at some of their flags by hand. There is nothing to compare them with.
- Whether following the suggestions wins more rounds. Four matches can't show that.
