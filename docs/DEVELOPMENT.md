# Development

Reze is native on every platform. There is no web engine and no Qt app any more.

| Part | Language | Folder |
| --- | --- | --- |
| Shared engine: Markdown model, maths, PDF export, portable notes | Rust | `reze-core/` |
| Desktop app for Linux, Windows and macOS (GPUI) | Rust | `desktop/gpui/` |
| Android app (Jetpack Compose) | Kotlin + Rust (JNI) | `android/` |
| Agent CLI and MCP server (`reze agent …`, built into the desktop app) | Rust | `desktop/gpui/src/agent_cli/` |
| Agent relay server | TypeScript | `agent-relay/` |
| Packaging and release scripts | Python, Node, shell | `packaging/`, `scripts/` |

## Desktop

Use Rust stable (1.98 or newer). PDF typesetting is embedded; no external Pandoc or Typst executable is required. On Ubuntu the build needs:

```sh
sudo apt-get install libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libvulkan-dev \
  libxcb1-dev libx11-xcb-dev libxcb-xkb-dev libfontconfig-dev libfreetype-dev libasound2-dev
```

```sh
cargo test --locked --manifest-path reze-core/Cargo.toml
cargo test --locked --manifest-path desktop/gpui/Cargo.toml
cargo run --release --manifest-path desktop/gpui/Cargo.toml
```

Release packages come from `packaging/linux/` (built on Ubuntu 20.04, see `packaging/linux/gpui/`), `packaging/windows/package.ps1` and `packaging/macos/make-dmg.sh`.

Python cells in notes use the interpreter chosen in Settings. NumPy and Matplotlib are needed for plotting cells. Python execution is explicit and local, but is not a security sandbox.

## Android

Install JDK 17, SDK platform 37, build tools 36, NDK 27.1.12297006, host Python 3.13, and the Rust target `aarch64-linux-android`.

Android's unit tests run against the shared Rust core built for your computer; `npm run android:release` builds it. To run Gradle's tests on their own, build it first and say where it is:

```sh
cargo build --locked --release --lib --features host-jni --manifest-path reze-core/Cargo.toml
cd android && REZE_HOST_CORE="$PWD/../reze-core/target/release/libreze_core.so" ./gradlew :app:testDebugUnitTest  # .dylib on macOS
```

```sh
rustup target add aarch64-linux-android
export ANDROID_HOME=/path/to/android-sdk
export REZE_BUILD_PYTHON=/path/to/python3.13
npm run android:release
```

The build script locks concurrent builds, limits Cargo jobs to four and Gradle workers to two, and caps the Gradle heap at 1536 MB. Set `REZE_BUILD_CPUS` to restrict CPU affinity when desired.

Output: `android/app/build/outputs/apk/release/`. Distribution signing uses `REZE_KEYSTORE`, `REZE_STORE_PASSWORD`, `REZE_KEY_ALIAS`, and `REZE_KEY_PASSWORD`. Do not commit keystores or credentials. Without signing variables, the artifact is unsigned and must not be distributed.

CI publication requires distribution signing secrets or a locally signed release APK attached to the release draft. It verifies the upgrade certificate, non-debuggable variant, 16-KB alignment, and clean tagged source before publication. Never replace the signing identity to work around an installation failure.

## Shared components and boundaries

- The desktop app (GPUI) and the Android app (Compose Material 3 Expressive) draw their own interfaces; both read notes through the Rust engine.
- Rust / Typst / MiTeX handles typeset PDF export and portable-note operations.
- Headless CLI export never runs code implicitly.
- Android has bundled Python 3.13, NumPy, and Matplotlib in a separate app-owned worker. Desktop uses the selected interpreter.

Review [platform parity](PLATFORM-PARITY.md), [gestures and math repair](GESTURES-AND-MATH-REPAIR.md), [large-note performance](LARGE-NOTE-PERFORMANCE.md), and [verification](VERIFICATION.md) when changing shared behavior.

Keep third-party notices intact. See [desktop notices](../desktop/NOTICE.md), [UI licenses](../public/third-party-ui-licenses.txt), and the MIT copyright in [LICENSE](../LICENSE).
