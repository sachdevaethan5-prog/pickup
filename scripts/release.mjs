// The last step of `npm run release`: checks what was just built and puts the files to attach to the
// GitHub release in one folder. It publishes nothing. docs/RELEASING.md has the whole routine.
//
//   node scripts/release.mjs calls     builds the call helper (call-line/) and its package. Every
//                                      release build runs it (tauri.conf.json, beforeBuildCommand).
//
// The name, version, repository and update key all come from src-tauri/tauri.conf.json.
import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = (f) => fs.readFileSync(path.join(repo, f), "utf8");

/** What a release is called and where it's downloaded from. */
export function release(conf = JSON.parse(read("src-tauri/tauri.conf.json"))) {
  const { productName, version, mainBinaryName, plugins } = conf;
  const [endpoint] = plugins.updater.endpoints;
  const base = /^(https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/releases)\/latest\/download\/latest\.json$/.exec(endpoint)?.[1];
  if (!base) throw new Error(`the update address isn't a GitHub release's latest.json: ${endpoint}`);
  const setup = `${productName}_${version}_x64-setup.exe`;
  return { version, setup, app: `${mainBinaryName}.exe`, tag: `v${version}`, url: `${base}/download/v${version}/${setup}`, pubkey: plugins.updater.pubkey.trim() };
}

/** The other files that carry the version. The installer checks the command's (windows/hooks.nsh). */
export function versions() {
  const cargo = (f) => /^\[package\][^[]*?^version\s*=\s*"([^"]+)"/m.exec(read(f))?.[1];
  return {
    "package.json": JSON.parse(read("package.json")).version,
    "src-tauri/Cargo.toml": cargo("src-tauri/Cargo.toml"),
    "src-tauri/crates/tug-cli/Cargo.toml": cargo("src-tauri/crates/tug-cli/Cargo.toml"),
  };
}

/** What's wrong with a built exe: this PC's folders in it, or a C++ runtime other PCs may not have. */
export function exeProblems(bytes, folders) {
  const out = [];
  for (const f of folders) {
    const forms = [f, f.replaceAll("\\", "/")].flatMap((p) => [Buffer.from(p), Buffer.from(p, "utf16le")]);
    if (forms.some((b) => bytes.includes(b))) out.push(`has ${f} in it`);
  }
  const dll = /(?:vcruntime|msvcp)\d+\w*\.dll/i.exec(bytes.toString("latin1"));
  if (dll) out.push(`needs ${dll[0]}, which isn't part of Windows`);
  return out;
}

/** The newest `<version>/x64/makeappx.exe` in folders named by version, or null. */
export function newestMakeappx(places) {
  const number = (v) => v.split(".").map((n) => n.padStart(8, "0")).join(".");
  const found = places.flatMap((dir) => (fs.existsSync(dir) ? fs.readdirSync(dir) : [])
    .filter((v) => /^\d+(\.\d+)+$/.test(v))
    .map((v) => ({ v: number(v), exe: path.join(dir, v, "x64", "makeappx.exe") })))
    .filter(({ exe }) => fs.existsSync(exe));
  return found.sort((a, b) => (a.v < b.v ? 1 : -1))[0]?.exe ?? null;
}

/** Microsoft's program that makes .msix packages: the one in MAKEAPPX, or the Windows SDK's, or NuGet's. */
function makeappx() {
  if (process.env.MAKEAPPX) {
    if (fs.existsSync(process.env.MAKEAPPX)) return process.env.MAKEAPPX;
    throw new Error(`MAKEAPPX says ${process.env.MAKEAPPX}, and there's no such file`);
  }
  const nuget = path.join(process.env.NUGET_PACKAGES ?? path.join(os.homedir(), ".nuget", "packages"), "microsoft.windows.sdk.buildtools");
  const exe = newestMakeappx([
    path.join(process.env["ProgramFiles(x86)"] ?? "C:\\Program Files (x86)", "Windows Kits", "10", "bin"),
    ...(fs.existsSync(nuget) ? fs.readdirSync(nuget).map((v) => path.join(nuget, v, "bin")) : []),
  ]);
  if (exe) return exe;
  throw new Error("makeappx.exe is missing, and the call helper's package is made with it. Install the Windows SDK (winget install Microsoft.WindowsSDK.10.0.26100), or unzip the NuGet package Microsoft.Windows.SDK.BuildTools and set MAKEAPPX to its bin\\<version>\\x64\\makeappx.exe");
}

/** The call helper as the installer takes it: the program, and the package that lets it have the iPhone's calls. */
function calls() {
  // `tauri build --debug` works without it: src-tauri/build.rs puts empty files there.
  if (process.env.TAURI_ENV_DEBUG === "true") return;
  const tool = makeappx(); // before the build, so a missing one doesn't cost minutes
  const crate = path.join(repo, "call-line");
  execFileSync("cargo", ["build", "--release", "--locked", "--manifest-path", path.join(crate, "Cargo.toml")], { cwd: repo, stdio: "inherit" });
  const built = path.join(path.resolve(process.env.CARGO_TARGET_DIR ?? path.join(crate, "target")), "release");
  const binaries = path.join(repo, "src-tauri", "binaries");
  fs.mkdirSync(binaries, { recursive: true });
  fs.copyFileSync(path.join(built, "pickup-line.exe"), path.join(binaries, "pickup-line.exe"));
  const pkg = path.join(built, "calls-package");
  fs.rmSync(pkg, { recursive: true, force: true });
  fs.cpSync(path.join(crate, "package"), pkg, { recursive: true });
  fs.copyFileSync(path.join(built, "pickup-line.exe"), path.join(pkg, "pickup-line.exe"));
  execFileSync(tool, ["pack", "/o", "/d", pkg, "/p", path.join(binaries, "pickup-calls.msix")], { stdio: ["ignore", "ignore", "inherit"] });
  console.log("Call helper: src-tauri/binaries/pickup-line.exe and pickup-calls.msix");
}

/** The key id in a minisign public key or signature, as Tauri writes them (base64 of the file). */
export function keyId(b64) {
  const [comment, line] = Buffer.from(b64.trim(), "base64").toString().split(/\r?\n/);
  const raw = Buffer.from(line ?? "", "base64");
  return comment.startsWith("untrusted comment:") && raw.length >= 42 ? raw.toString("hex", 2, 10) : null;
}

/** latest.json, which installed copies read to find the new version. */
export function latestJson({ version, url, pubkey }, signature, date = new Date()) {
  if (!keyId(pubkey) || keyId(pubkey) !== keyId(signature)) throw new Error("the installer wasn't signed with the key in tauri.conf.json, so installed copies would refuse it");
  return { version, pub_date: date.toISOString(), platforms: { "windows-x86_64": { url, signature: signature.trim() } } };
}

function main() {
  const r = release();
  const off = Object.entries(versions()).filter(([, v]) => v !== r.version);
  if (off.length) throw new Error(`tauri.conf.json says ${r.version}, but ${off.map(([f, v]) => `${f} says ${v}`).join(" and ")}`);

  const target = path.resolve(process.env.CARGO_TARGET_DIR ?? path.join(repo, "src-tauri", "target"));
  const built = path.join(target, "release");
  const bad = [path.join(built, r.app), ...["tug-cli.exe", "pickup-line.exe"].map((f) => path.join(repo, "src-tauri/binaries", f))].flatMap((f) =>
    exeProblems(fs.readFileSync(f), [os.homedir(), repo, target]).map((p) => `${path.basename(f)} ${p}`),
  );
  if (bad.length) throw new Error(bad.join("\n"));

  const out = path.join(built, "upload");
  fs.rmSync(out, { recursive: true, force: true });
  fs.mkdirSync(out);
  const setup = path.join(out, r.setup);
  fs.copyFileSync(path.join(built, "bundle", "nsis", r.setup), setup);
  if (r.pubkey) {
    if (!process.env.TAURI_SIGNING_PRIVATE_KEY_PATH) throw new Error("this version updates itself, so it has to be signed: set TAURI_SIGNING_PRIVATE_KEY_PATH (docs/RELEASING.md)");
    execFileSync(process.execPath, [path.join(repo, "node_modules/@tauri-apps/cli/tauri.js"), "signer", "sign", "--app-version", r.version, setup], { stdio: "inherit" });
    fs.writeFileSync(path.join(out, "latest.json"), JSON.stringify(latestJson(r, fs.readFileSync(`${setup}.sig`, "utf8")), null, 2) + "\n");
    fs.rmSync(`${setup}.sig`);
  }
  fs.writeFileSync(path.join(out, "SHA256SUMS.txt"), `${crypto.createHash("sha256").update(fs.readFileSync(setup)).digest("hex")}  ${r.setup}\n`);
  console.log(`\nPickup ${r.version} is ready. Attach everything in this folder to a release tagged ${r.tag}:\n${out}`);
  if (!r.pubkey) console.log("This version can't update itself: there's no update key yet (docs/RELEASING.md).");
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    if (process.argv[2] === "calls") calls();
    else main();
  } catch (e) {
    console.error(`FAILED: ${e.message}`);
    process.exitCode = 1;
  }
}
