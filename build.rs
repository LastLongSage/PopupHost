fn main() {
    println!("cargo:rerun-if-changed=assets/popup.ico");
    println!("cargo:rerun-if-changed=assets/popup.rc");
    embed_resource::compile("assets/popup.rc", embed_resource::NONE)
        .manifest_required()
        .expect("compile Windows icon resource");
}
