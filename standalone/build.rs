use std::path::Path;

fn main() {
    stage_web_assets();

    #[cfg(windows)]
    embed_windows_resources();
}

#[cfg(windows)]
fn embed_windows_resources() {
    println!("cargo:rerun-if-changed=icons/icon.ico");

    let mut res = winresource::WindowsResource::new();

    res.set_icon("icons/icon.ico");
    res.set("ProductName", "Input Overlay");
    res.set("FileDescription", "Input Overlay");
    res.compile().expect("failed to embed Windows resources");
}

fn stage_web_assets() {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();

    let repo_root = Path::new(&manifest_dir)
        .join("..")
        .canonicalize()
        .expect("failed to resolve repo root");

    let web_src = repo_root.join("web");
    let staging = Path::new(&manifest_dir).join("web-bundle");

    println!("cargo:rerun-if-changed={}", web_src.display());

    if staging.exists() {
        std::fs::remove_dir_all(&staging).unwrap();
    }

    const SKIP: &[&str] = &["media", ".idea"];

    std::fs::create_dir_all(&staging).unwrap();

    for entry in std::fs::read_dir(&web_src).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();

        if SKIP.iter().any(|skip| *skip == name_str.as_ref()) {
            continue;
        }

        let dst = staging.join(&name);

        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &dst);
        } else {
            std::fs::copy(entry.path(), dst).unwrap();
        }
    }

    mark_local_instance(&staging);
}

fn mark_local_instance(staging: &Path) {
    let consts_path = staging.join("scripts/consts.js");
    let contents = std::fs::read_to_string(&consts_path).unwrap();

    let patched = contents.replacen(
        "export const LOCAL_INSTANCE = false;",
        "export const LOCAL_INSTANCE = true;",
        1,
    );

    std::fs::write(&consts_path, patched).unwrap();
}

fn copy_dir(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();

    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();

        //for analogsense js submodul
        if entry.file_name() == ".git" {
            continue;
        }

        let dst_path = dst.join(entry.file_name());

        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &dst_path);
        } else {
            std::fs::copy(entry.path(), dst_path).unwrap();
        }
    }
}
