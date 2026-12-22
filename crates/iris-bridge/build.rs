fn packed_version(version: &str) -> u64 {
    let mut parts = [0u64; 4];
    for (index, part) in version.split('.').take(4).enumerate() {
        let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
        parts[index] = digits.parse::<u64>().unwrap_or(0) & 0xFFFF;
    }
    (parts[0] << 48) | (parts[1] << 32) | (parts[2] << 16) | parts[3]
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../resources/icons/iris.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_string());
    let packed = packed_version(&version);
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("../../resources/icons/iris.ico");
    resource.set("ProductName", "Iris");
    resource.set("FileDescription", "Iris Bridge");
    resource.set("OriginalFilename", "iris-bridge.exe");
    resource.set("InternalName", "iris-bridge");
    resource.set("CompanyName", "Randy");
    resource.set("LegalCopyright", "Copyright (c) 2026 Randy");
    resource.set_version_info(winresource::VersionInfo::FILEVERSION, packed);
    resource.set_version_info(winresource::VersionInfo::PRODUCTVERSION, packed);
    resource.set_language(0x0409);
    resource
        .compile()
        .expect("failed to compile Windows resources for iris-bridge.exe");
}
