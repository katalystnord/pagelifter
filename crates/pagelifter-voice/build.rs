// Voice capture's native library (sherpa-onnx, with its own ONNX Runtime)
// is copied next to each program by its build; find it there, also when
// the program is started directly rather than by cargo.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
    }
}
