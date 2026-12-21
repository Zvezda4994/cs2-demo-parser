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
