/// Embed the portable agent skill (every file, images included) so the
/// app can export it as a .zip and refresh installed copies.
fn embed_skill(output: &std::path::Path) {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../../docs/skills/super-md");
    let root = root.canonicalize().expect("the skill folder docs/skills/super-md is missing");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut files = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        println!("cargo:rerun-if-changed={}", dir.display());
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            if name.starts_with('.') || name == "local-preferences.md" {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                println!("cargo:rerun-if-changed={}", path.display());
                files.push(path);
            }
        }
    }
    files.sort();
    let mut code = String::from("pub(crate) const SKILL_FILES: &[(&str, &[u8])] = &[\n");
    for path in files {
        let relative = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        code.push_str(&format!("    ({:?}, include_bytes!({:?})),\n", relative, path.display().to_string()));
    }
    code.push_str("];\n");
    std::fs::write(output.join("skill_files.rs"), code).unwrap();
}
