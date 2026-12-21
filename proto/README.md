# Protobuf definitions

These files come from https://github.com/SteamDatabase/Protobufs (folder `csgo`,
commit `0178ee201105b5e9cbfb1addba3f57ff993f5095`). I did not edit them.

I only copied the files that the parser needs plus the files they import. The
build script in `crates/parser/build.rs` compiles them with `protox`, which is a
protobuf compiler written in Rust, so `protoc` does not have to be installed.
