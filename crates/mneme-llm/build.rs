//! On Linux, keeps whisper.cpp's static ggml out of this crate's test
//! binaries' dynamic symbol table, as src-tauri/build.rs does for the app:
//! otherwise libllama.so binds to it and aborts (tests/one_process.rs).

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg-tests=-Wl,--exclude-libs,ALL");
    }
}
