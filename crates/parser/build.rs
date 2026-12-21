//! Compiles the .proto files in /proto into Rust structs.

use protox::prost_reflect::prost_types::{field_descriptor_proto::Type, DescriptorProto};

/// Strings that players can choose. A name can be cut off in the middle of a
/// character, and then it is not valid UTF-8. The generated code would refuse the
/// whole message, so I read these fields as bytes, which look the same in the file.
const RAW_STRINGS: [(&str, &str); 2] =
    [("CMsgPlayerInfo", "name"), ("CSVCMsg_GameEvent.key_t", "val_string")];

fn make_bytes(message: &mut DescriptorProto, parent: &str) {
    let name = format!("{parent}{}", message.name());
    for field in &mut message.field {
        if RAW_STRINGS.contains(&(name.as_str(), field.name())) {
            field.set_type(Type::Bytes);
        }
    }
    for nested in &mut message.nested_type {
        make_bytes(nested, &format!("{name}."));
    }
}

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
    println!("cargo:rerun-if-changed=build.rs");
    let mut descriptors = protox::compile(files, [proto_dir])?;
    for message in descriptors.file.iter_mut().flat_map(|f| &mut f.message_type) {
        make_bytes(message, "");
    }
    let mut config = prost_build::Config::new();
    // Valve's files have comments with indentation that rustdoc would try to
    // compile as code examples.
    config.disable_comments(["."]);
    config.compile_fds(descriptors)?;
    Ok(())
}
