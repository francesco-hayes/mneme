// Spike only. llama-cpp-sys-2's build script (0.1.161, under Cargo 1.100's
// build folder layout) hard-links the llama.cpp dylibs into
// target/<profile>/build/, so the binaries look for them there.
fn main() {
    println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/build");
}
