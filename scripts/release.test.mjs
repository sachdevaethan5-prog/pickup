import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { exeProblems, keyId, latestJson, newestMakeappx, release, versions } from "./release.mjs";

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = (f) => fs.readFileSync(path.join(repo, f), "utf8").replace(/\r\n/g, "\n");
const conf = JSON.parse(read("src-tauri/tauri.conf.json"));

test("the app accepts the release this makes", () => {
  const policy = read("src-tauri/src/updater/policy.rs");
  const constant = (name) => new RegExp(`pub const ${name}: &str = "([^"]+)";`).exec(policy)[1];
  const r = release();
  assert.equal(conf.plugins.updater.endpoints[0], constant("ENDPOINT"));
  assert.ok(r.url.startsWith(constant("DOWNLOAD_PREFIX")), r.url);
  assert.ok(policy.includes(`format!("${constant("DOWNLOAD_PREFIX").replace("/download/", "/tag/v")}{v}")`), "the release page is in the same repository, tagged v<version>");
  assert.match(r.setup, /^[\w.-]+$/, "a name GitHub keeps as it is");
});

test("the names and version come from tauri.conf.json", () => {
  const r = release({ productName: "App", version: "1.2.3", mainBinaryName: "app", plugins: { updater: { pubkey: "", endpoints: ["https://github.com/someone/app/releases/latest/download/latest.json"] } } });
  assert.deepEqual(r, { version: "1.2.3", setup: "App_1.2.3_x64-setup.exe", app: "app.exe", tag: "v1.2.3", url: "https://github.com/someone/app/releases/download/v1.2.3/App_1.2.3_x64-setup.exe", pubkey: "" });
  assert.throws(() => release({ ...conf, plugins: { updater: { pubkey: "", endpoints: ["https://example.com/latest.json"] } } }), /isn't a GitHub release/);
});

test("every file says the same version", () => {
  for (const [file, v] of Object.entries(versions())) assert.equal(v, conf.version, file);
});

test("an exe with this PC's folders or a missing runtime is refused", () => {
  const home = "C:\\Users\\example";
  for (const text of [Buffer.from("at C:\\Users\\example\\x.rs"), Buffer.from("at C:/Users/example/x.rs"), Buffer.from("C:\\Users\\example\\x", "utf16le")])
    assert.equal(exeProblems(Buffer.concat([Buffer.from([0, 1]), text]), [home]).length, 1);
  assert.match(exeProblems(Buffer.from("\0KERNEL32.dll\0VCRUNTIME140_1.dll\0"), [home])[0], /VCRUNTIME140_1\.dll/);
  assert.deepEqual(exeProblems(Buffer.from("\0KERNEL32.dll\0/cargo/registry/x.rs"), [home]), []);
});

test("the call helper is built before the app and installed beside it", () => {
  assert.match(conf.build.beforeBuildCommand, / && node scripts\/release\.mjs calls$/);
  assert.equal(conf.bundle.resources["binaries/pickup-line.exe"], "pickup-line.exe");
  assert.equal(conf.bundle.resources["binaries/pickup-calls.msix"], "pickup-calls.msix");
  assert.match(read("call-line/package/AppxManifest.xml"), /<Application Id="App" Executable="pickup-line\.exe"/);
});

test("the newest makeappx.exe is taken, by version and not by spelling", (t) => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pickup-sdk-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const at = (v) => path.join(dir, v, "x64", "makeappx.exe");
  for (const v of ["10.0.9200.0", "10.0.26100.0", "10.0.22621.0", "x64"]) {
    fs.mkdirSync(path.dirname(at(v)), { recursive: true });
    fs.writeFileSync(at(v), "");
  }
  fs.mkdirSync(path.join(dir, "10.0.99999.0")); // a version without the tool
  assert.equal(newestMakeappx([path.join(dir, "missing"), dir]), at("10.0.26100.0"));
  assert.equal(newestMakeappx([path.join(dir, "missing")]), null);
});

test("latest.json is only made for an installer signed with the app's own key", () => {
  // Made-up bytes in minisign's layout: no real key exists for them.
  const fake = (kind, id, size) => Buffer.from(`untrusted comment: x\n${Buffer.concat([Buffer.from(kind), Buffer.from(id, "hex"), Buffer.alloc(size, 1)]).toString("base64")}\n`).toString("base64");
  const r = { ...release(), pubkey: fake("Ed", "0102030405060708", 32) };
  assert.equal(keyId(r.pubkey), "0102030405060708");
  const signature = fake("ED", "0102030405060708", 64);
  assert.deepEqual(latestJson(r, `${signature}\n`, new Date(0)), { version: r.version, pub_date: "1970-01-01T00:00:00.000Z", platforms: { "windows-x86_64": { url: r.url, signature } } });
  assert.throws(() => latestJson(r, fake("ED", "1111111111111111", 64)), /wasn't signed with the key/);
  assert.throws(() => latestJson({ ...r, pubkey: "" }, signature), /wasn't signed with the key/);
});

// src-tauri/windows/hooks.nsh: the installer must replace bin\pickup.exe even while an AI tool runs it, and fail (not report success) when it can't.
const hooks = () => read("src-tauri/windows/hooks.nsh");
/** hooks.nsh without its macros and comments: what NSIS compiles where the template includes it. */
const outsideMacros = (nsh) =>
  nsh
    .replace(/^!macro [\s\S]*?^!macroend$/gm, "")
    .split("\n")
    .filter((l) => !/^\s*;/.test(l))
    .join("\n");

test("the installer hooks stop and check the tug command the bundle installs", () => {
  const nsh = hooks();
  assert.equal(conf.bundle.windows.nsis.installerHooks, "./windows/hooks.nsh");
  const target = conf.bundle.resources["binaries/tug-cli.exe"];
  assert.equal(target, "bin/pickup.exe");
  const command = `$INSTDIR\\${target.replaceAll("/", "\\")}`;
  assert.ok(nsh.includes(`!define TUG_COMMAND "${command}"`), `TUG_COMMAND is ${command}`);
  assert.match(nsh, /^!macro NSIS_HOOK_PREINSTALL$[\s\S]*?Call TugStopCommand[\s\S]*?^!macroend$/m);
  assert.match(nsh, /^!macro NSIS_HOOK_POSTINSTALL$[\s\S]*?--version[\s\S]*?^!macroend$/m);
  // A failure must reach a silent install's exit code.
  assert.match(nsh, /^!macro TugFail [\s\S]*?SetErrorLevel 2[\s\S]*?Abort[\s\S]*?^!macroend$/m);
});

test("the installer closes Pickup, then the calls helper beside it, before it copies", () => {
  const nsh = hooks();
  assert.ok(nsh.includes('!define TUG_CALLS "$INSTDIR\\pickup-line.exe"'));
  assert.match(nsh, /^!macro NSIS_HOOK_PREINSTALL$[\s\S]*?CheckIfAppIsRunning[\s\S]*?StrCpy \$TugFile "\$\{TUG_CALLS\}"[\s\S]*?Call TugStopCommand[\s\S]*?^!macroend$/m);
});

test("the post-install check expects exactly what pickup --version prints", () => {
  const main = read("src-tauri/crates/tug-cli/src/main.rs");
  assert.ok(main.includes('println!("Pickup {}", env!("CARGO_PKG_VERSION"));'), "tug-cli prints `Pickup <version>`");
  assert.ok(hooks().includes('$1 != "Pickup ${VERSION}"'), "hooks.nsh compares with `Pickup ${VERSION}`");
});

test("the installer hooks only use the template's defines and variables inside macros", () => {
  // The template includes hooks.nsh before it declares these, so a function using one won't build.
  const outside = outsideMacros(hooks());
  for (const name of ["${VERSION}", "${PRODUCTNAME}", "${MAINBINARYNAME}", "$PassiveMode", "$UpdateMode"]) {
    assert.ok(!outside.includes(name), `${name} is used outside a macro in hooks.nsh`);
  }
  assert.equal(outsideMacros("!macro A\n  $PassiveMode\n!macroend\n; $UpdateMode\nFunction F\nFunctionEnd").trim(), "Function F\nFunctionEnd");
});
