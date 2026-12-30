use std::path::Path;

fn main() {
    stage_web_assets();
    build_rmlui_bridge();

    #[cfg(windows)]
    embed_windows_resources();
}

fn build_rmlui_bridge() {
    println!("cargo:rerun-if-changed=rmlui-bridge");

    let mut config = cmake::Config::new("rmlui-bridge");

    config.profile("Release").build_target("rmlui_bridge");

    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        for lang in ["C", "CXX"] {
            config.define(format!("CMAKE_{lang}_FLAGS_RELEASE"), "-nologo -MD -O2 -Ob2 -DNDEBUG -Brepro -W0");
        }
    }

    let dst = config.build();

    let libs = dst.join("build").join("libs");

    println!("cargo:rustc-link-search=native={}", libs.display());

    let mut names: Vec<String> = std::fs::read_dir(&libs)
        .expect("rmlui-bridge build produced no libs folder")
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;

            name.strip_suffix(".lib")
                .map(str::to_string)
                .or_else(|| name.strip_prefix("lib")?.strip_suffix(".a").map(str::to_string))
        })
        .filter(|name| !name.starts_with("rmlui_debugger"))
        .collect();

    let rank = |name: &str| {
        ["rmlui_bridge", "rmlui", "freetype", "glfw"]
            .iter()
            .position(|prefix| name.starts_with(prefix))
            .unwrap_or(usize::MAX)
    };

    names.sort_by_key(|name| rank(name));

    for name in names {
        println!("cargo:rustc-link-lib=static={name}");
    }

    match std::env::var("CARGO_CFG_TARGET_OS").unwrap().as_str() {
        "windows" => {
            for lib in ["opengl32", "user32", "gdi32", "shell32"] {
                println!("cargo:rustc-link-lib={lib}");
            }
        }

        "linux" => {
            for lib in ["GL", "X11", "dl", "pthread", "m", "stdc++"] {
                println!("cargo:rustc-link-lib={lib}");
            }
        }

        _ => {}
    }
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
