//! Embeds the app icon and the manifest (PerMonitorV2, longPathAware, asInvoker) into DynamicIsland.exe.

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=../src/DynamicIsland/Assets/app.ico");
    embed_resource::compile("app.rc", embed_resource::NONE).manifest_required().unwrap();
}
