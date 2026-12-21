//! Compiles the .proto files in /proto into Rust structs.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let proto_dir = "../../proto";
    let files = [
        "demo.proto",
        "netmessages.proto",
        "networkbasetypes.proto",
        "gameevents.proto",
        "cs_gameevents.proto",
    ];
    println!("cargo:rerun-if-changed={proto_dir}");
    let descriptors = protox::compile(files, [proto_dir])?;
    let mut config = prost_build::Config::new();
    // Valve's files have comments with indentation that rustdoc would try to
    // compile as code examples.
    config.disable_comments(["."]);
    config.compile_fds(descriptors)?;
    Ok(())
}
