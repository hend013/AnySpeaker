use std::env;
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=../assets/anyspeaker.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../assets/anyspeaker.ico")
            .set("ProductName", "AnySpeaker")
            .set("FileDescription", "AnySpeaker")
            .set("OriginalFilename", "AnySpeaker.exe");
        if env::var("TARGET").unwrap() == "x86_64-pc-windows-gnu" && !cfg!(windows) {
            res.set_windres_path("x86_64-w64-mingw32-windres")
                .set_ar_path("x86_64-w64-mingw32-ar");
        }
        res.compile()
            .expect("Could not embed AnySpeaker application icon");
    }
}
