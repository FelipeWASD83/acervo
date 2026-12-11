use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=native.manifest");
    println!("cargo:rerun-if-changed=../../icon/icon.ico");
    println!("cargo:rerun-if-changed=../../ui/i18n.js");
    // the resource file is written here so the version block follows Cargo.toml: install.ps1 reads the version of
    // acervo.exe from it (ProductVersion), as it did from the Tauri build
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let ver = std::env::var("CARGO_PKG_VERSION").unwrap();
    let nums: Vec<u16> = ver.split('.').map(|n| n.parse().unwrap_or(0)).chain(std::iter::repeat(0)).take(4).collect();
    let comma = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
    let esc = |p: PathBuf| p.to_string_lossy().replace('\\', "\\\\");
    let rc = format!(
        r#"1 ICON "{icon}"
1 24 "{manifest}"
1 VERSIONINFO
FILEVERSION {comma}
PRODUCTVERSION {comma}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "github"
      VALUE "FileDescription", "Acervo"
      VALUE "FileVersion", "{ver}"
      VALUE "InternalName", "acervo"
      VALUE "OriginalFilename", "acervo.exe"
      VALUE "ProductName", "Acervo"
      VALUE "ProductVersion", "{ver}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        icon = esc(dir.join("../../icon/icon.ico")),
        manifest = esc(dir.join("native.manifest")),
    );
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("native.rc");
    std::fs::write(&out, rc).unwrap();
    embed_resource::compile(&out, embed_resource::NONE).manifest_optional().unwrap();
}
