use std::path::{Path, PathBuf};
use std::{env, fs};

fn main() {
    println!("cargo:rerun-if-env-changed=CUPRUM_NSIS_CORE");
    println!("cargo:rerun-if-env-changed=CUPRUM_APP_ICON");
    let Ok(out) = env::var("OUT_DIR") else {
        return;
    };
    let out = PathBuf::from(out);
    embed("CUPRUM_NSIS_CORE", "nsis_core.bin", &out);
    embed("CUPRUM_APP_ICON", "app_icon.ico", &out);
}

fn embed(variable: &str, name: &str, out: &Path) {
    let Some(path) = env::var_os(variable).map(PathBuf::from) else {
        if let Err(error) = fs::write(out.join(name), []) {
            panic!("cannot write {name}: {error}");
        }
        return;
    };
    println!("cargo:rerun-if-changed={}", path.display());
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => panic!("cannot read {}: {error}", path.display()),
    };
    if let Err(error) = fs::write(out.join(name), bytes) {
        panic!("cannot write {name}: {error}");
    }
}
