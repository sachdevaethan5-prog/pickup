use std::path::{Path, PathBuf};

fn main() {
    // tauri-build embeds icons/icon.ico into the exe but doesn't watch it, so an
    // icon change alone would otherwise ship the stale icon.
    println!("cargo:rerun-if-changed=icons/icon.ico");
    embed_tugboat_page();
    ensure_binaries();
    delay_load_common_controls_in_debug();
    test_manifest_for_gnu();
    tauri_build::build()
}

/// The unit-test exe (`cargo test`, so `npm run check` and CI) links the whole app but, unlike
/// tug.exe, gets no application manifest: tauri-build embeds it for binaries only. Whether it then
/// imports `TaskDialogIndirect` (a function only ComCtl32 v6 has, used by Tauri's dialog and menu
/// crates) depends on which of their code units the linker happens to pull in, and when it does,
/// Windows refuses to start the tests at all (STATUS_ENTRYPOINT_NOT_FOUND) before a single one
/// runs. Delay-loading ComCtl32 resolves it on first use instead, which a test never makes. Only
/// debug builds (tests, `tauri dev`); the release exe links exactly as before, and a debug tug.exe
/// still gets v6 through its own manifest when it does open a dialog.
fn delay_load_common_controls_in_debug() {
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if msvc && std::env::var("PROFILE").as_deref() == Ok("debug") {
        println!("cargo:rustc-link-arg=/DELAYLOAD:comctl32.dll");
        println!("cargo:rustc-link-lib=delayimp");
    }
}

/// The same problem with the GNU toolchain, whose linker can't delay-load: debug exes get a manifest
/// that asks for ComCtl32 v6. (tug.exe already has one that asks for the same, so its debug build
/// warns that there are two.) `windres` comes with the toolchain.
fn test_manifest_for_gnu() {
    let gnu = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
    if !gnu || std::env::var("PROFILE").as_deref() != Ok("debug") {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(
        out.join("test.manifest"),
        r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0"><dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency></assembly>"#,
    )
    .expect("write the test manifest");
    std::fs::write(out.join("test.rc"), "1 24 \"test.manifest\"\n").expect("write test.rc");
    let made = std::process::Command::new("windres")
        .args(["test.rc", "test-manifest.o"])
        .current_dir(&out)
        .status();
    if made.is_ok_and(|s| s.success()) {
        println!("cargo:rustc-link-arg={}", out.join("test-manifest.o").display());
    } else {
        println!("cargo:warning=windres isn't on the PATH, so `cargo test` may not start");
    }
}

/// Two programs of our own ship inside the install folder (tauri.conf.json `bundle.resources`), and
/// tauri-build insists their files exist: the `pickup` command (`crates/tug-cli`, installed as
/// `bin\pickup.exe`) and the call helper with its package (`call-line`). A debug build or a bare
/// `cargo test` gets empty stand-ins, so checks don't need them built first (Settings hides the command
/// while it's empty). A release build must have the real ones, so a forgotten step fails loudly
/// instead of shipping a dud.
fn ensure_binaries() {
    for (name, magic, how) in [
        ("tug-cli.exe", b"MZ", "npm run build:cli -- --release"),
        ("pickup-line.exe", b"MZ", "node scripts/release.mjs calls"),
        ("pickup-calls.msix", b"PK", "node scripts/release.mjs calls"),
    ] {
        let file = Path::new("binaries").join(name);
        println!("cargo:rerun-if-changed={}", file.display());
        if std::fs::read(&file).is_ok_and(|b| b.starts_with(magic)) {
            continue;
        }
        if std::env::var("PROFILE").as_deref() == Ok("release") {
            panic!("binaries/{name} is missing: run `{how}` before a release build");
        }
        if !file.exists() {
            std::fs::create_dir_all("binaries").expect("create binaries/");
            std::fs::write(&file, b"").expect("write a placeholder");
        }
    }
}

/// Embed the Tugboat phone page (built by `npm run build` into `tugboat-page/dist`) as a table of
/// `(url path, bytes)` for `src/tugboat/page.rs`. The `tugboat-page` folder is committed (only its
/// `dist` is ignored), so cargo can watch it and re-embed whenever the page is rebuilt. With no
/// build yet (a bare `cargo test`), a placeholder page stands in.
fn embed_tugboat_page() {
    println!("cargo:rerun-if-changed=tugboat-page");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let dist = Path::new("tugboat-page").join("dist");
    let mut files = Vec::new();
    if dist.join("index.html").is_file() {
        collect(&dist, &dist, &mut files);
    }
    files.sort();
    let mut table = String::from("static ASSETS: &[(&str, &[u8])] = &[\n");
    if files.is_empty() {
        let placeholder = out.join("tugboat-placeholder.html");
        std::fs::write(
            &placeholder,
            "<!doctype html><meta charset=utf-8><title>Wi-Fi Drop · Pickup</title>\
             <p>The Tugboat page wasn't built. Run <code>npm run build</code>.</p>",
        )
        .expect("write the placeholder page");
        files.push(("/index.html".to_string(), placeholder));
    }
    for (url, path) in &files {
        let abs = std::fs::canonicalize(path).expect("canonicalize a Tugboat page file");
        table.push_str(&format!(
            "    ({url:?}, include_bytes!({:?})),\n",
            abs.display().to_string()
        ));
    }
    table.push_str("];\n");
    std::fs::write(out.join("tugboat_page.rs"), table).expect("write tugboat_page.rs");
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(root, &path, out);
        } else {
            let rel = path.strip_prefix(root).expect("inside the dist folder");
            let url = format!("/{}", rel.to_string_lossy().replace('\\', "/"));
            out.push((url, path));
        }
    }
}
