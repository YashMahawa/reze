Static weights of Manrope and JetBrains Mono, made from the variable fonts
in `smd-core/fonts` using FontTools. Both are under the SIL Open Font
License 1.1: see `public/licenses/manrope.txt` and
`public/licenses/jetbrains-mono.txt`.

To regenerate with Rust, run the following from desktop/gpui using the shared
Cargo target directory. On macOS with Command Line Tools only, add
`--features gpui_platform/runtime_shaders` before the double dash.

    cargo run --locked --release --example static_fonts -- /tmp/reze-font-test

Compare the staged faces with the bundled fonts before replacing them.
