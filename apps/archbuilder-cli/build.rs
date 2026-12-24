//! File properties and icon of the Windows program.

include!("../../packaging/windows/resource.rs");

fn main() -> std::io::Result<()> {
    embed("ArchBuilder command line", "archbuilder-cli.exe")
}
