//! The saved accounts: one file, encrypted by Windows for this Windows user (DPAPI), so a copy of
//! it is no use on another PC or in another account. Written whole and then swapped in. A file
//! that can't be read is left exactly as it is: it may hold the only copy of somebody's keys.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::totp::Key;

const FILE: &str = "authenticator.dat";
/// Mixed into the encryption, so another program's file can't be mistaken for this one.
const ENTROPY: &[u8] = b"Pickup authenticator accounts v1";
const VERSION: u32 = 1;

/// Not `Debug`: it holds a key.
#[derive(Clone, Serialize, Deserialize)]
pub struct Account {
    pub id: u32,
    pub name: String,
    pub sites: Vec<String>,
    /// Type the code by itself.
    pub fill: bool,
    pub key: Key,
}

#[derive(Serialize, Deserialize)]
struct Contents {
    version: u32,
    accounts: Vec<Account>,
}

pub struct Vault {
    path: PathBuf,
    accounts: Vec<Account>,
    /// There's a file and it couldn't be read. Nothing is saved until that's sorted out.
    unreadable: bool,
}

impl Vault {
    pub fn open(folder: &Path) -> Vault {
        let mut v = Vault {
            path: folder.join(FILE),
            accounts: Vec::new(),
            unreadable: false,
        };
        v.reload();
        v
    }

    fn reload(&mut self) {
        match read(&self.path) {
            Ok(accounts) => {
                self.accounts = accounts;
                self.unreadable = false;
            }
            Err(e) => {
                log::error!("authenticator: the saved accounts can't be read ({e}); left as they are");
                self.unreadable = true;
            }
        }
    }

    pub fn accounts(&self) -> &[Account] {
        &self.accounts
    }

    pub fn unreadable(&self) -> bool {
        self.unreadable
    }

    /// Change the accounts and save them. Nothing changes if saving fails.
    pub fn change<T>(&mut self, f: impl FnOnce(&mut Vec<Account>) -> Result<T, String>) -> Result<T, String> {
        if self.unreadable {
            // It may only have been in use a moment ago.
            self.reload();
        }
        if self.unreadable {
            return Err("Pickup can't read your saved accounts, so it won't write over them.".into());
        }
        let mut next = self.accounts.clone();
        let done = f(&mut next)?;
        write(&self.path, &next).map_err(|e| {
            log::error!("authenticator: couldn't save the accounts: {e}");
            "Couldn't save that. Nothing was changed.".to_string()
        })?;
        self.accounts = next;
        Ok(done)
    }

    /// Start over with an empty list, keeping the file that can't be read next to it.
    pub fn set_aside(&mut self, now_ms: i64) -> Result<(), String> {
        self.reload();
        if self.unreadable {
            let kept = self.path.with_extension(format!("{now_ms}.unreadable"));
            std::fs::rename(&self.path, kept).map_err(|e| {
                log::error!("authenticator: couldn't set the unreadable accounts aside: {e}");
                "Couldn't set the old file aside.".to_string()
            })?;
            self.reload();
        }
        Ok(())
    }
}

/// Errors say which step failed, never what was in the file.
fn read(path: &Path) -> Result<Vec<Account>, String> {
    let sealed = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("read: {}", e.kind())),
    };
    let plain = unseal(&sealed)?;
    let contents: Contents = serde_json::from_slice(&plain).map_err(|_| "not the expected contents")?;
    if contents.version != VERSION || !contents.accounts.iter().all(|a| a.key.is_usable()) {
        return Err("made by another version".into());
    }
    Ok(contents.accounts)
}

fn write(path: &Path, accounts: &[Account]) -> Result<(), String> {
    let plain = Zeroizing::new(
        serde_json::to_vec(&Contents {
            version: VERSION,
            accounts: accounts.to_vec(),
        })
        .map_err(|_| "contents")?,
    );
    let sealed = seal(&plain)?;
    let part = path.with_extension("part");
    let done = std::fs::File::create(&part)
        .and_then(|mut f| f.write_all(&sealed).and_then(|()| f.sync_all()))
        .and_then(|()| std::fs::rename(&part, path));
    done.map_err(|e| {
        let _ = std::fs::remove_file(&part);
        format!("write: {}", e.kind())
    })
}

#[cfg(windows)]
fn seal(plain: &[u8]) -> Result<Vec<u8>, String> {
    dpapi(plain, true).map(|v| v.to_vec())
}

#[cfg(windows)]
fn unseal(sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
    dpapi(sealed, false)
}

#[cfg(windows)]
fn dpapi(input: &[u8], protect: bool) -> Result<Zeroizing<Vec<u8>>, String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    use zeroize::Zeroize;

    let blob = |b: &[u8]| CRYPT_INTEGER_BLOB {
        cbData: b.len() as u32,
        pbData: b.as_ptr().cast_mut(),
    };
    let (data, entropy) = (blob(input), blob(ENTROPY));
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: Windows only reads the two input blobs, which outlive the call. The output is
    // allocated by Windows, copied, wiped and freed here.
    unsafe {
        if protect {
            CryptProtectData(
                &data,
                None,
                Some(&entropy),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &data,
                None,
                Some(&entropy),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
        .map_err(|e| format!("Windows said {:#x}", e.code().0))?;
        let bytes = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let copy = Zeroizing::new(bytes.to_vec());
        bytes.zeroize();
        LocalFree(Some(HLOCAL(out.pbData.cast())));
        Ok(copy)
    }
}

/// Only Windows can keep the keys, so nothing is ever written anywhere else.
#[cfg(not(windows))]
fn seal(_: &[u8]) -> Result<Vec<u8>, String> {
    Err("needs Windows".into())
}

#[cfg(not(windows))]
fn unseal(_: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
    Err("needs Windows".into())
}

#[cfg(all(test, windows))]
mod tests {
    use super::super::totp;
    use super::*;

    /// The RFC's key.
    const KEY: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Folder {
            let p = std::env::temp_dir().join(format!("pickup-vault-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Folder(p)
        }
        fn files(&self) -> usize {
            std::fs::read_dir(&self.0).unwrap().count()
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn add(v: &mut Vault, id: u32) -> Result<(), String> {
        v.change(|a| {
            a.push(Account {
                id,
                name: "Acme".into(),
                sites: vec!["acme.test".into()],
                fill: true,
                key: totp::read(KEY).ok().unwrap().key,
            });
            Ok(())
        })
    }

    #[test]
    fn keeps_accounts_and_nothing_readable() {
        let dir = Folder::new("keeps");
        let mut v = Vault::open(&dir.0);
        assert!(v.accounts().is_empty() && !v.unreadable(), "no file is an empty list");
        add(&mut v, 1).unwrap();
        add(&mut v, 2).unwrap();
        let again = Vault::open(&dir.0);
        assert_eq!(again.accounts().len(), 2);
        assert_eq!(again.accounts()[0].key.code(59), "287082");
        let raw = std::fs::read(dir.0.join(FILE)).unwrap();
        for secret in [&b"12345678901234567890"[..], KEY.as_bytes(), b"Acme", b"acme.test"] {
            assert!(!raw.windows(secret.len()).any(|w| w == secret));
        }
        assert_eq!(dir.files(), 1, "no half-written copy left behind");
    }

    #[test]
    fn an_unreadable_file_is_kept_until_it_is_set_aside() {
        let dir = Folder::new("unreadable");
        let path = dir.0.join(FILE);
        add(&mut Vault::open(&dir.0), 1).unwrap();
        let good = std::fs::read(&path).unwrap();
        let mut bad = good.clone();
        let middle = bad.len() / 2;
        bad[middle] ^= 1;
        std::fs::write(&path, &bad).unwrap();

        let mut v = Vault::open(&dir.0);
        assert!(v.unreadable() && v.accounts().is_empty());
        assert!(add(&mut v, 2).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bad, "not touched");

        // Readable again (it was only locked, or put back): carries on with what's in it.
        std::fs::write(&path, &good).unwrap();
        add(&mut v, 2).unwrap();
        assert_eq!(v.accounts().len(), 2);

        std::fs::write(&path, &bad).unwrap();
        let mut v = Vault::open(&dir.0);
        v.set_aside(7).unwrap();
        assert!(!v.unreadable() && v.accounts().is_empty());
        assert_eq!(
            std::fs::read(dir.0.join("authenticator.7.unreadable")).unwrap(),
            bad,
            "kept"
        );
        add(&mut v, 3).unwrap();
    }

    #[test]
    fn a_change_that_fails_changes_nothing() {
        let dir = Folder::new("fails");
        let mut v = Vault::open(&dir.0);
        add(&mut v, 1).unwrap();
        let refused: Result<(), String> = v.change(|a| {
            a.clear();
            Err("no".into())
        });
        assert!(refused.is_err());
        assert_eq!(v.accounts().len(), 1);
        // And one that can't be written.
        std::fs::remove_dir_all(&dir.0).unwrap();
        assert!(add(&mut v, 2).is_err());
        assert_eq!(v.accounts().len(), 1);
    }

    #[test]
    fn only_our_own_file_opens() {
        let sealed = seal(b"{}").unwrap();
        assert_eq!(unseal(&sealed).unwrap().as_slice(), b"{}");
        assert!(unseal(b"").is_err() && unseal(b"{}").is_err());
        let dir = Folder::new("version");
        std::fs::write(dir.0.join(FILE), seal(br#"{"version":2,"accounts":[]}"#).unwrap()).unwrap();
        assert!(Vault::open(&dir.0).unreadable(), "a newer Pickup's file");
    }
}
