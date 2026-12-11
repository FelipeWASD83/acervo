fn main() {
    println!("cargo:rerun-if-changed=native.rc");
    println!("cargo:rerun-if-changed=native.manifest");
    println!("cargo:rerun-if-changed=../../icon/icon.ico");
    println!("cargo:rerun-if-changed=../../ui/i18n.js");
    embed_resource::compile("native.rc", embed_resource::NONE).manifest_optional().unwrap();
}
