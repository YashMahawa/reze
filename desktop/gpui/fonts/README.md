Static weights of Manrope and JetBrains Mono, made from the variable fonts
in `reze-core/fonts` using FontTools. Both are under the SIL Open Font
License 1.1: see `public/licenses/manrope.txt` and
`public/licenses/jetbrains-mono.txt`.

To regenerate with Rust, run the following from desktop/gpui using the shared
Cargo target directory. On macOS with Command Line Tools only, add
`--features gpui_platform/runtime_shaders` before the double dash.

    cargo run --locked --release --example static_fonts -- /tmp/reze-font-test

Compare the staged faces with the bundled fonts before replacing them.

The Italic faces lean those static Manrope weights, and JetBrains Mono's
Regular (for italic code comments), by a 0.2 shear (about
11.3°, as Pango leans a face with no italic), because GPUI on macOS draws a
missing italic upright. Regenerate them, from the static weights, with:

    cargo run --locked --release --example oblique_fonts -- /tmp/reze-font-test
