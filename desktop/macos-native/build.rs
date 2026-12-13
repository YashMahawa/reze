use std::{env, path::PathBuf};

include!("../embed_skill.rs");

fn main() {
    embed_skill(&PathBuf::from(env::var_os("OUT_DIR").unwrap()));
}
