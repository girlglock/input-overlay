use std::path::Path;

//what soup needs for analog keyboards
//0=both 1=linux 2=shitdows
const SOUP_SOURCES: &[(&str, u8)] = &[
    ("AnalogueKeyboard", 0),
    ("CpuInfo", 1),
    ("DigitalKeyboard", 0),
    ("HardwareRng", 1),
    ("HidReportDescriptor", 1),
    ("Process", 2),
    ("SharedLibrary", 1),
    ("alloc", 0),
    ("base", 0),
    ("filesystem", 1),
    ("hwHid", 0),
    ("rand", 1),
    ("string", 1),
    ("unicode", 2),
];

fn main() {
    let soup = Path::new("Soup/soup");

    if !soup.join("AnalogueKeyboard.cpp").is_file() {
        panic!("common/Soup IS MISSING");
    }

    println!("cargo:rerun-if-changed=soup-bridge");
    println!("cargo:rerun-if-changed=Soup/soup");

    let mut build = cc::Build::new();

    build
        .cpp(true)
        .std("c++20")
        .include("Soup")
        .file("soup-bridge/analog.cpp")
        .warnings(false)
        .opt_level(2);

    if build.get_compiler().is_like_msvc() {
        let static_crt = std::env::var("CARGO_CFG_TARGET_FEATURE").is_ok_and(|features| features.contains("crt-static"));

        build
            .no_default_flags(true)
            .flag("-nologo")
            .flag(if static_crt { "-MT" } else { "-MD" })
            .flag("-O2")
            
            //msvc only reports the real cpp version with this
            .flag("/Zc:__cplusplus")
            .flag("/EHsc");
    }

    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let current = if windows { 2 } else { 1 };

    for (name, platform) in SOUP_SOURCES {
        if *platform == 0 || *platform == current {
            build.file(soup.join(format!("{name}.cpp")));
        }
    }

    build.compile("soup_analog");

    //soup pulls most of its windows libs in with #pragma comment but thoe two
    if windows {
        for lib in ["setupapi", "ntdll"] {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
}
