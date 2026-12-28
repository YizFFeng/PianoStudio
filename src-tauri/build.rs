fn main() {
    println!("cargo:rustc-link-lib=comdlg32");
    tauri_build::build();
    let path = std::path::Path::new("../native").canonicalize().unwrap();
    println!("cargo:rerun-if-changed=../native");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .file("../native/bridge.cpp")
        .compile("bridge");
    println!("cargo:rustc-link-search=native={}", path.display());
    println!("cargo:rustc-link-lib=dylib=sfizz");
}
