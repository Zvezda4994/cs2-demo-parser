# Decisions

Choices I made when something was ambiguous, and why. Newest at the bottom.

## 1. GNU Rust toolchain instead of MSVC

My machine had no Rust and no Visual Studio build tools. The MSVC target needs
several GB of Microsoft tools and admin rights. The `x86_64-pc-windows-gnu`
toolchain comes with its own linker, so I installed that with rustup for my user
only. The code does not depend on this choice.

## 2. Which demo is held out

I have four demos. Three are Mirage. One is Overpass, from a newer game build,
and has 9 named players. I held out the Overpass one. It is the hardest test
because the map, the build and the player count were never seen during
development. The downside is that my development demos are all one map.

I did print the oracle's header, kill count and round count for all four when I
picked, so I know the totals of the held-out demo. I did not look at anything
else in it before the final test.

Demo file names contain match ids that can be used to look up the match, so the
repo only calls them `dev1`, `dev2`, `dev3` and `holdout`. The real paths are in
`demos.local.json`, which is ignored by git.

## 3. protox instead of protoc

`prost-build` normally needs the `protoc` program. `protox` does the same job as
a Rust crate, so `cargo build` works with nothing else installed.

## 4. No memory mapping

Memory mapping the demo needs `unsafe` (another process could change the file
while I read it). Reading 300 MB into memory takes a fraction of a second, so I
do that and keep `unsafe_code = "forbid"` for the workspace.

## 5. Two places where I don't follow the oracle

The comparison finds two differences with `demoparser2` that I looked into and
kept. The script checks for exactly these cases, so any other difference in the
same events still fails.

- `round_officially_ended`: the oracle returns every one twice, at the same
  ticks. The demo has each of them once.
- `player_connect`: the oracle lists the event but returns no rows. The demo has
  them, and a `player_connect_full` follows for the same slot each time.

## 6. Events see the state at the end of their tick

In a packet, events can come before or after the entity update of the same tick.
I hold events back until the entities are updated, so an event handler always
sees the end of the tick. The one thing to watch: a player who dies has health 0
in the `player_death` handler. For the state before a death I use the tick
before.

## 7. Only living players have per-tick records

`Match::ticks` has a record per player per tick while they are alive. A dead
player has no position that means anything, and leaving them out saves about a
third of the memory. Money and equipment per round are stored in the round.

## 8. Damage is health that was really lost

The `player_hurt` event reports the damage of the bullet. That can be more than
the victim had left, and it is rounded down. I subtract the health after the hit
from the health before it. This gives exactly the damage number of the in-game
scoreboard for every player in all development demos, which the oracle script
checks. `demoparser2` has no such number, so here the game itself is the oracle.

## 9. Start money

The game has a field for the money at the start of a round, but at the start of
overtime it keeps an old value while the real money is reset to 10000. I use the
real money at the first tick of the round.

## 10. When a round starts and ends

A round starts when the freeze time begins and nobody has won yet. It is decided
when the game rules entity names a winner. It lasts until the next freeze time,
so a kill after the round is decided still belongs to that round, as it does on
the in-game scoreboard.

If the round counter goes back (a restart or a loaded backup), the rounds that
are played again replace the old ones. None of my demos have this, so that part
is only covered by a unit test.

## 11. Definitions behind the stats

- Trade: the killer dies to a teammate of the victim within 5 seconds, in the
  same round.
- Opening duel: the first kill of the round that is not a team kill.
- KAST: a round with a kill, an assist, survival, or a traded death. Survival
  means alive when the round is decided.
- Clutch: the last living player of a team against at least one enemy, counted
  once per team and round, from the moment the last teammate dies.
- A round only counts for a player who was alive when the freeze time ended.
- Utility damage and assists follow the scoreboard of the game. A grenade that
  hits someone before it goes off is not utility damage, and helping to kill your
  own teammate is not an assist.

I checked them in two ways. Kills, deaths, assists, headshots, damage and utility
damage have to equal the in-game scoreboard. The rest is calculated a second time
in Python from the oracle's data. I wrote both versions, so a wrong idea can be in
both. That happened: both counted assists for the victim's teammates, and only
the scoreboard showed it.

## 12. Thresholds of the review rules

All thresholds are constants with a comment at the top of
`crates/analysis/src/review/rules.rs`. Where they come from:

- Far from teammates is more than 1000 units. In the development demos (498 deaths
  in play to an enemy with a teammate alive, all ten players) 39% (62 of 157) of the
  deaths with a teammate within 450 units were traded, 18% (34 of 184) between 450 and
  1000, and 6% (10 of 157) beyond that.
- Shooting while moving uses the number that the game itself sends with every
  bullet: how much of the inaccuracy comes from movement. The rule asks for more
  than half. No speed limit per weapon was needed.
- The rest (0.5 s of blindness left, 2 grenades, 20 s into the round, the money
  limits, the distances for a repeek) are my choices. They are not measured, so
  those rules get medium confidence at most, except where money and armor are plain
  facts.

Every rule prints its values, so a flag can be checked by hand.

## 13. Repeeking needs to know who saw whom

The demo has no line of sight. It has a bit mask of who has spotted a player, which
is only updated about every half second, and in 36% of the deaths (210 of 576 deaths
to an enemy in the development demos) the killer's bit is not set. I count contact as spotted, hit or shot in the direction of
the enemy, and only flag a clear pattern: contact, a break, moved away and came
back to nearly the same spot and angle. The rule misses many repeeks. In the
development demos it fires in 18 of 575 deaths in play, and never for me.

## 14. The cost of a death

To rank mistakes I need to know what a death costs. I fit a formula with two
numbers on who is alive: odds of T = (T alive / CT alive)^3.6, times 1.2 with the
bomb planted. The data is 618 situations from 3 matches. Leaving one match out
moves the 3.6 between 3.1 and 5.0, so it is a rough number. It is good enough to
say that a death in a 2v2 costs more than one in a 5v1. It ignores money, time and
position.

The cost is what the death cost, not what the mistake cost. A death with three
flags counts fully for all three. So I print it as an estimate and say that the
numbers can't be added up.

## 15. Confidence, and comparing with the others

A flag counts for 1.0, 0.7 or 0.4 of its cost with high, medium or low confidence.
These weights are a choice. High means that the values are facts in the demo. It
does not mean that the other play would have won the round.

Next to my rate I print the rate of the other nine players in the same matches.
Without that, "untraded death" looks terrible: 82% (41 of 50) over all four demos.
Everyone else has 80% (482 of 605), so it is mostly how these matches go. What these
are a share of is in 21.

## 16. How far the review is checked

The oracle script works out three rules (untraded, far, unused utility) again from
the oracle's data for every death of every player and gets the same deaths. The
other rules only have unit tests with made-up situations and the flags I looked at
by hand.

## 17. Only change what is measurably faster

I kept three of six speedups. The others made no difference or made it slower, and
code that is harder to read has to earn that. The numbers are in RESULTS.md.

## 18. Utility and positions

- A flash counts if the enemy is blind for at least a second. Shorter ones hardly
  change a fight.
- The game counts flashed enemies too. My count without the one second limit is up to
  3 higher per player and match. I tried limits from 0 to 2 seconds, with and without
  dead players and time after the round. None gives the same numbers, so I don't know
  the game's definition and don't claim to have it.
- Kills in the table of places count where I stood, not where the enemy was. I want to
  know which spots work for me.
- "Others" adds up everyone else in the same matches, teammates and enemies.

## 19. Heatmaps without a map picture

The radar pictures belong to Valve and are not in the demo. I draw every square that
any player walked on in grey, which gives the shape of the map. Height is ignored, so
the two floors of Nuke or Vertigo end up in one picture.

## 20. The web report

One HTML file with the styles and pictures in it. It loads nothing from the internet,
so it can be opened from disk. Player names are chosen by strangers and are escaped
everywhere. Reports contain those names, so they go to `out/`, which git ignores.

## 21. What the rates are a share of

My first version printed "64 deaths" and next to it rates out of 63, without saying so.
Looking into it showed that more was wrong than the label:

- 64 is right for the scoreboard. One of them was after the round was decided, so the
  rules never looked at it and 63 is right for the rates.
- Deaths in the freeze time counted as judged. They are players who disconnect. There are
  3 in my four demos, none of them mine. Two of the players came back and played the
  round, and the win chance formula had them as dead for all of it.
- "Untraded" and "too far" can't happen to the last one alive, but those deaths were in
  the base. I am the last one alive more often than the others, so it made me look
  better: 65% against 70%, while it is really 82% (41 of 50) against 80% (482 of 605).

So a death is in play from the end of the freeze time until the round is decided, and only
those are judged. Each rule has its own base: for untraded and too far, deaths in play to
an enemy with a teammate alive; for a poor buy, rounds played; for the rest, all deaths in
play. Every rate is stored and printed with its count and base, and the oracle script
works both out again.

## 22. The demo goes into the parser in pieces

A browser tab should not need 300 MB for the file and as much again for the match. So
there is a second way in: `DemoStream` takes the file in pieces and only keeps the bytes
of a frame that is not complete yet. It shares the code that reads a frame and the code
that decodes it with `DemoParser`, so there is no second parser. The fuzz test runs each
damaged file both ways and wants the same match and the same error message. The command
line tool uses it for matches too.

A frame can now have at most 16 MB in the file. Before, the size of the file was the
limit, but someone who gets pieces does not know that size.

I did not make the tick records smaller. With the file gone, they are 66 to 82 MB per
demo and the module needs 120 to 186 MB in total. If that is ever too much, the
velocity could go (12 of 60 bytes), because it can be worked out from the positions.

## 23. No wasm-bindgen

wasm-bindgen writes the code between JavaScript and Rust, but it needs its own program for
the build and I would not be able to explain what it writes. I only have eight functions
that take and return numbers, and two buffers for bytes, so I wrote that by hand.

This is the only place with the word unsafe: `#[no_mangle]` on the exported functions.
The compiler counts it as unsafe because two functions with one name would be undefined
behavior. There is no unsafe block. All other crates still forbid it.

## 24. One crate for all output

The HTML report, the JSON and the CSV moved from the command line tool to `crates/output`.
The page shows the HTML that comes out of it. So there is one report and not two that
drift apart, and the escaping of names is in one place.

## 25. The same floats everywhere

The first comparison between browser and command line tool had 34 to 50 values per demo
that differed in the last digit. `powf`, `atan2` and `hypot` are not rounded the same way
on every system. I calculate them in 64 bits now and round to 32 at the end. That is
not a proof that they can never differ, but the comparison has no differences left.

## 26. What the page may load

The page has a content security policy: scripts, styles and requests only from its own
folder. So even a mistake of mine could not send a demo to another site. The policy is in
a meta tag, because GitHub Pages can't set headers, and that does not cover the worker.
For the worker there is only the check, which records every request of both: all of them
are GET requests for files of the page.

No threads in the browser: they need two headers that GitHub Pages can't send. A new
worker is started for every demo, because WebAssembly memory can grow but not shrink.

## 27. The sample match

It is one of my own matches. Names became "Player 1" to "Player 10", and Steam IDs and
the build number are gone. The HTML for each player is written in advance, so the page
does not even load the parser for it. Positions, ticks and the score are real, so someone
who has the same demo could recognize it. I think that is fine: they already know who
played.
