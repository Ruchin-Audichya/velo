use std::path::{Path, PathBuf};

include!("../revision.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../revision.rs");
    revision();
}
