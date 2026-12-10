fn main() {
    println!("cargo:rerun-if-changed=tray.rc");
    println!("cargo:rerun-if-changed=../../icon/icon.ico");
    embed_resource::compile("tray.rc", embed_resource::NONE).manifest_optional().unwrap();
}
