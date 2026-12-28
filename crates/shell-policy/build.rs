fn main() {
    let src = std::path::Path::new("vendor/tree-sitter-bash/src");
    let mut config = cc::Build::new();
    config
        .std("c11")
        .include(src)
        .flag_if_supported("-Wno-unused-value")
        .flag_if_supported("-Wno-unused-parameter")
        .warnings(false);
    let parser = src.join("parser.c");
    config.file(&parser);
    println!("cargo:rerun-if-changed={}", parser.display());
    let scanner = src.join("scanner.c");
    if scanner.exists() {
        config.file(&scanner);
        println!("cargo:rerun-if-changed={}", scanner.display());
    }
    config.compile("tree-sitter-bash");
}
