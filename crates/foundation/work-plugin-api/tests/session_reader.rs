use std::path::Path;
use work_plugin_api::Archive;

#[test]
fn session_reader_packages_the_real_sdk_in_one_bounded_document() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/work-plugin-session-reader");
    let mut tar = tar::Builder::new(Vec::new());
    for name in [
        "plugin.json",
        "panels/component.json",
        "panels/client.json",
        "panels/reader.html",
        "panels/client/reader.mjs",
    ] {
        let data = if name.ends_with(".mjs") {
            format!(
                "{}\n{}",
                include_str!("../sdk/work.mjs"),
                std::fs::read_to_string(root.join("reader.mjs")).unwrap()
            )
            .into_bytes()
        } else {
            std::fs::read(root.join(name)).unwrap()
        };
        let mut header = tar::Header::new_ustar();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        tar.append_data(&mut header, name, data.as_slice()).unwrap();
    }
    let bytes = tar.into_inner().unwrap();
    assert!(Archive::parse(&bytes, "0.1.71").is_err());
    let archive = Archive::parse(&bytes, "0.1.72").unwrap();
    let bundle = archive.inspector_bundle().unwrap();
    assert!(bundle.is_interactive("reader"));
    let html = bundle.html("reader").unwrap();
    assert!(html.len() <= 65536 && html.contains("function panelScope"));
    assert_eq!(bundle.actions()["read"].capability, "desktop.tools.call");
    assert!(bundle.actions().values().all(|a| a.local_only));
}
