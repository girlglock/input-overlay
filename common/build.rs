use std::path::Path;

//what soup needs for analog keyboards
const SOUP_SOURCES: &[&str] = &[
    "AnalogueKeyboard",
    "BitReader",
    "CpuInfo",
    "DigitalKeyboard",
    "HardwareRng",
    "HidReportDescriptor",
    "Key",
    "LcgRng",
    "Module",
    "Pattern",
    "Pointer",
    "Process",
    "ProcessHandle",
    "Range",
    "Reader",
    "Regex",
    "RegexConstraint",
    "RegexGroup",
    "RegexGroupConstraint",
    "SharedLibrary",
    "Writer",
    "alloc",
    "base",
    "bitutil",
    "filesystem",
    "hwHid",
    "memGuard",
    "os",
    "rand",
    "string",
    "unicode",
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

    for name in SOUP_SOURCES {
        build.file(soup.join(format!("{name}.cpp")));
    }

    build.compile("soup_analog");

    //soup pulls most of its windows libs in with #pragma comment but thoe two
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        for lib in ["setupapi", "ntdll"] {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
}
