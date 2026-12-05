fn main() {
    // Fathom (MIT, vendor/fathom): the Syzygy endgame table reader. Built as C++ so
    // every compiler (MSVC included) has its atomics and mutex.
    let mut fathom = cc::Build::new();
    fathom.cpp(true).file("vendor/fathom/tbprobe.c").include("vendor/fathom").define("TB_NO_HELPER_API", None).warnings(false);
    if fathom.get_compiler().is_like_msvc() {
        // cl.exe picks the language from the extension: /TP makes the .c file C++.
        fathom.flag("/TP").flag("/std:c++17").flag("/Zc:__cplusplus").flag("/EHsc");
    } else {
        fathom.flag("-x").flag("c++").flag("-std=c++17");
    }
    fathom.compile("fathom");
    println!("cargo:rerun-if-changed=vendor/fathom");
    tauri_build::build()
}
