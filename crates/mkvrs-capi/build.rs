//! Build script setting the shared library SONAME on Linux.

fn main() {
    #[cfg(target_os = "linux")]
    println!("cargo:rustc-cdylib-link-arg=-Wl,-soname,libmkvrs.so.0");
}
