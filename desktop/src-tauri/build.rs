fn main() {
    println!(
        "cargo:rustc-env=AG_BUILD={}-{}",
        std::env::var("PROFILE").unwrap(),
        std::env::var("OPT_LEVEL").unwrap()
    );
    tauri_build::build()
}
