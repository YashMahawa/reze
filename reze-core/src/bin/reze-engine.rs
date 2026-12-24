//! Headless typesetter and binary-safe portable-note CLI (`reze_core::engine_cli`).
fn main() {
    if let Err(error) = reze_core::engine_cli::run(std::env::args().skip(1).collect()) {
        eprintln!("{error:#}");
        std::process::exit(1);
    }
}
