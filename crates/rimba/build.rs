fn main() {
    // libcef.so sits next to the executable in the bundle.
    println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN");
}
