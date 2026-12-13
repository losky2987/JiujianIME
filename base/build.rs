#[path = "../build-support/windows_resource.rs"]
mod dll;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=../build-support/windows_resource.rs");
    dll::compile("base", "JiujianIME.Base")
}
