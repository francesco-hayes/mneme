use std::fs;
use std::path::{Path, PathBuf};

/// llama.cpp's six dylibs, under the names the app binary loads them by
/// (`@rpath/<name>`). The bundled notes engine (issue 038) links them.
const LLAMA_DYLIBS: [&str; 6] = [
    "libllama.0.dylib",
    "libllama-common.0.dylib",
    "libggml.0.dylib",
    "libggml-base.0.dylib",
    "libggml-cpu.0.dylib",
    "libggml-metal.0.dylib",
];

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        stage_llama_dylibs();
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        // Keeps whisper.cpp's static ggml out of the dynamic symbol table.
        // Without it libllama.so binds to whisper's older ggml and aborts on
        // its first graph (crates/mneme-llm/tests/one_process.rs).
        println!("cargo:rustc-link-arg=-Wl,--exclude-libs,ALL");
    }
    // With `bundle.macOS.frameworks` listed in tauri.conf.json, tauri-build
    // copies them to `target/Frameworks` (for `tauri dev`) and adds the
    // rpath `@executable_path/../Frameworks` to the binary. The bundler puts
    // them in `Mneme.app/Contents/Frameworks/` and signs them with the app.
    tauri_build::build()
}

/// Copies the six dylibs into `src-tauri/frameworks/` (git-ignored), where
/// tauri.conf.json's `bundle.macOS.frameworks` names them. Real files, not
/// the symlinks Cargo's output has.
///
/// `llama-cpp-sys-2` is a direct dependency of this crate for this: its
/// build script then runs first, and its `links = "llama"` metadata says
/// where it installed the libraries (`DEP_LLAMA_GGML_CMAKE_DIR`, inside the
/// `lib` folder that holds them).
fn stage_llama_dylibs() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = manifest_dir.join("frameworks");
    println!("cargo:rerun-if-env-changed=DEP_LLAMA_GGML_CMAKE_DIR");
    let lib_dir = std::env::var_os("DEP_LLAMA_GGML_CMAKE_DIR")
        .map(PathBuf::from)
        .and_then(|cmake| cmake.parent().map(Path::to_path_buf))
        .filter(|dir| dir.join(LLAMA_DYLIBS[0]).exists())
        .unwrap_or_else(|| {
            panic!(
                "llama.cpp's dylibs were not found: DEP_LLAMA_GGML_CMAKE_DIR is {:?}. \
                 Is llama-cpp-sys-2 still built with `dynamic-link`?",
                std::env::var_os("DEP_LLAMA_GGML_CMAKE_DIR")
            )
        });
    fs::create_dir_all(&out).unwrap();
    for name in LLAMA_DYLIBS {
        let from = lib_dir.join(name);
        let to = out.join(name);
        // `fs::copy` follows the `.0` symlink to the versioned file. Only a
        // changed file is written, so tauri-build does not rebuild for
        // nothing.
        let bytes = fs::read(&from).unwrap_or_else(|e| panic!("reading {}: {e}", from.display()));
        if fs::read(&to).ok().as_deref() != Some(bytes.as_slice()) {
            let _ = fs::remove_file(&to);
            fs::copy(&from, &to).unwrap_or_else(|e| panic!("copying {}: {e}", from.display()));
        }
    }
}
