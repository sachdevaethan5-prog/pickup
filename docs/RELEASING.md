# Releasing Pickup

Everything is built on your own PC. Nothing goes online until you publish the release on GitHub.

## Once, before the first release

- **makeappx.exe**, which packs the call helper. It comes with the Windows SDK
  (`winget install Microsoft.WindowsSDK.10.0.26100`). Without installing that, unzip Microsoft's NuGet package
  `Microsoft.Windows.SDK.BuildTools` and set `MAKEAPPX` to its `bin\<version>\x64\makeappx.exe`.
- **The update key**, see [below](#the-update-key).
- **The screen engine**, see [below](#the-screen-engine).
- On GitHub: **Settings > Pages > Source: GitHub Actions** for the site, and **Settings > Advanced Security > Private
  vulnerability reporting**, which SECURITY.md sends people to.

## Each release

1. Put the new version in `src-tauri/tauri.conf.json`, `package.json`, `src-tauri/Cargo.toml` and
   `src-tauri/crates/tug-cli/Cargo.toml`. A test fails if they differ.
   Say what is new in `src/lib/whatsNew.ts`, which Pickup shows after an update.
   If `call-line/` changed, raise the version in its `Cargo.toml` and in `package/AppxManifest.xml` too.
   Windows only replaces an installed helper with a higher one.
2. Run `npm run release`. It runs every test, builds the call helper, the command and the installer, checks the
   programs for this PC's folder names, and prints the folder with the files to upload.
3. Install Pickup from that folder and try it.
4. Commit and push.
5. On GitHub, make a release with the tag `v<version>`, attach every file in that folder and publish
   it. Don't mark it as a pre-release, or installed copies won't find it.

The installer isn't signed for Windows, so people see a warning the first time. Removing that takes a
code signing certificate, which is separate from the update key below.

## The update key

Installed copies only take an update that's signed with the key whose public half is in `plugins > updater > pubkey` in
`src-tauri/tauri.conf.json`. The key itself is `%USERPROFILE%\.tauri\pickup.key`, and its password is in Windows'
Credential Manager as "Pickup update key". Keep a second copy of both off this PC. Without them, installed copies can
never be updated again. Anyone who has both can sign an update that Pickup accepts.

Run this in the same window before `npm run release`. Paste the password from Credential Manager:

```powershell
$env:TAURI_SIGNING_PRIVATE_KEY_PATH = "$env:USERPROFILE\.tauri\pickup.key"
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = [Net.NetworkCredential]::new("", (Read-Host "Key password" -AsSecureString)).Password
```

`npm run release` then signs the installer and adds `latest.json`, which installed copies read to find the new
version. If the key is wrong or missing, it stops.

A fork of Pickup needs a key of its own: `npx tauri signer generate -w "$env:USERPROFILE\.tauri\<name>.key"`, and what's
in the `.pub` file goes into `pubkey`. With an empty `pubkey`, Pickup never looks for updates and says so in
**Settings > About**.

## The screen engine

The screen link runs through agent-iphone, which people download themselves. It has the AGPL-3.0 license and Pickup has
MIT, so it stays a separate program: Pickup starts it and talks to it over stdin and stdout, and never bundles or links it.

Pickup works with [the original](https://github.com/minpeter/agent-iphone). The live picture on the **iPhone** page and
the quick way to read a long conversation need [the changed version](https://github.com/sachdevaethan5-prog/agent-iphone), a fork of
it. For a new version of that:

1. Commit to the fork's branch `pickup`. Each changed file says at its top what was changed and when, which the license
   asks for. Leave `LICENSE`, `LICENSE-MIT` and `THIRD_PARTY_NOTICES` in place.
2. Tag the exact commit, build from that tag, and attach the programs with the three license files to a release of the
   **fork**. Whoever gets the program can then get its source in the same place, which is what the AGPL asks. Never attach
   it to a Pickup release or put it in the installer.
