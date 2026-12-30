fn main() {
  tauri_build::build();
  // Tauri only links its icon and Common Controls manifest into binary targets.
  if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
    && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
  {
    let out = std::env::var_os("OUT_DIR").expect("Cargo build output directory");
    let resource = std::path::PathBuf::from(out).join("resource.lib");
    println!("cargo:rustc-link-arg-examples={}", resource.display());
  }
}
