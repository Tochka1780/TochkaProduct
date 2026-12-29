fn main() {
    println!("cargo:rerun-if-env-changed=TOCHKA_BUILD_ID");
    let build_id = std::env::var("TOCHKA_BUILD_ID").unwrap_or_else(|_| "dev".to_string());
    println!("cargo:rustc-env=TOCHKA_BUILD_ID={build_id}");
}
