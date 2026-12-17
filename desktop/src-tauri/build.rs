fn main() {
    let manifest = "../../pubspec.yaml";
    println!("cargo:rerun-if-changed={manifest}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=icons/wcmusic.rc");
        println!("cargo:rerun-if-changed=icons/icon.ico");
        embed_resource::compile(
            "icons/wcmusic.rc",
            embed_resource::ParamsIncludeDirs(["icons"]),
        )
        .manifest_required()
        .expect("嵌入 Windows 应用图标失败");
    }
    let pubspec = std::fs::read_to_string(manifest).expect("读取 pubspec.yaml 失败");
    let version = pubspec
        .lines()
        .find_map(|line| line.strip_prefix("version: "))
        .and_then(|value| value.split_once('+'))
        .map(|(version, _)| version)
        .expect("pubspec.yaml 缺少发布版本");
    println!("cargo:rustc-env=WCMUSIC_VERSION={version}");
}
