fn main() {
    // As wc3-run's: the guest needs the low 4 GB, so macOS's __PAGEZERO is
    // shrunk and the image put above them; a 64 MB stack.
    match (std::env::var("CARGO_CFG_TARGET_OS").as_deref(), std::env::var("CARGO_CFG_TARGET_ENV").as_deref()) {
        (Ok("macos"), _) => {
            for a in ["-pagezero_size,0x1000", "-image_base,0x200000000", "-no_pie", "-stack_size,0x4000000"] {
                println!("cargo:rustc-link-arg-bins=-Wl,{a}");
            }
        }
        (Ok("windows"), Ok("msvc")) => println!("cargo:rustc-link-arg-bins=/STACK:67108864"),
        (Ok("windows"), _) => println!("cargo:rustc-link-arg-bins=-Wl,--stack,67108864"),
        _ => {}
    }
}
