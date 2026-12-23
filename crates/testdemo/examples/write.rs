//! Writes the made-up match to a file, for tests that need a real one.
//! `cargo run -p test-demo --example write -- made_up.dem`

fn main() -> std::io::Result<()> {
    let path = std::env::args().nth(1).unwrap_or_else(|| "made_up.dem".into());
    std::fs::write(path, test_demo::match_file())
}
