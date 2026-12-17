# Contributing

Read [AGENTS.md](AGENTS.md) for protocol compatibility and resource budgets.
Keep changes focused. Describe how you tested them and which devices still need checking.

From the workspace root, run:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
(cd android-app && ./gradlew :app:assembleFullDebug)
```

## Android native libraries

Gradle packages the checked-in `libmeshlink_ffi.so` files under
`android-app/app/src/main/jniLibs/{arm64-v8a,x86_64}/`. It does not rebuild Rust.
After native changes, install the Android NDK, set `ANDROID_NDK_HOME` to its
version directory and run from the repository root with rustup:

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-ndk --locked
cargo ndk -p 29 -t arm64-v8a -t x86_64 -o android-app/app/src/main/jniLibs build --locked --release --lib -p meshlink-ffi
```

For API changes, regenerate Kotlin via [the macOS instructions in section 5.1](SETUP_GUIDE.md).
Reassemble the APK and test both ABIs when possible. Keep signing material local.
