#![forbid(unsafe_code)]

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    for path in [
        "app.rc",
        "app.manifest",
        "../../assets/icons/app.ico",
        "../../assets/icons/tray.ico",
        "../../assets/icons/tray@2x.ico",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }

    let numeric_version = concat!(
        "PINLET_FILE_VERSION=",
        env!("CARGO_PKG_VERSION_MAJOR"),
        ",",
        env!("CARGO_PKG_VERSION_MINOR"),
        ",",
        env!("CARGO_PKG_VERSION_PATCH"),
        ",0"
    );
    let text_version = concat!("PINLET_VERSION_TEXT=\"", env!("CARGO_PKG_VERSION"), "\"");
    embed_resource::compile_for("app.rc", ["pinlet"], [numeric_version, text_version])
        .manifest_required()
        .expect("failed to embed Pinlet's Windows manifest and icons");
}
