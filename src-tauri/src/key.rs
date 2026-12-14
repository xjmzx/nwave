//! The signing key: an nsec in the system keychain (macOS Keychain, Secret
//! Service on Linux, Credential Manager on Windows). After nshot's `key.rs`.
//!
//! It comes in once, when it is pasted, and never goes back out: the interface
//! is only ever given the public key. nwave does not make keys, and does not
//! replace one that is there: it has to be removed first.

use keyring::{Entry, Error};
use nostr::prelude::*;

const USER: &str = "nsec";

/// Debug builds have an entry of their own, so a dev run never touches the key
/// the installed app holds.
pub const DEV: bool = cfg!(debug_assertions);
const SERVICE: &str = if DEV {
    "uk.fizx.nwave-dev"
} else {
    "uk.fizx.nwave"
};

fn entry() -> Result<Entry, String> {
    Entry::new(SERVICE, USER).map_err(|e| format!("cannot open the keychain: {e}"))
}

/// The errors leave out what was typed: it may be a mistyped secret.
fn parse(secret: &str) -> Result<Keys, String> {
    let secret = secret.trim();
    let sk = if secret.starts_with("nsec1") {
        SecretKey::from_bech32(secret).map_err(|_| "that is not a valid nsec")?
    } else {
        SecretKey::from_hex(secret).map_err(|_| "expected an nsec, or 64 hex digits")?
    };
    Ok(Keys::new(sk))
}

/// Store a key, then read it back: a write that cannot be read back is an
/// error now, not a surprise when publishing.
pub fn store(secret: &str) -> Result<PublicKey, String> {
    store_in(entry, secret)
}

/// The stored key; `None` if there is none. A keychain that cannot be read is
/// an error, never "none".
pub fn load() -> Result<Option<Keys>, String> {
    load_from(&entry()?)
}

/// Remove the key. None there is not an error.
pub fn clear() -> Result<(), String> {
    clear_in(&entry()?)
}

fn store_in(entry: impl Fn() -> Result<Entry, String>, secret: &str) -> Result<PublicKey, String> {
    let keys = parse(secret)?;
    if load_from(&entry()?)?.is_some() {
        return Err("a key is already stored: remove it first".into());
    }
    let nsec = keys.secret_key().to_bech32().map_err(|e| e.to_string())?;
    entry()?
        .set_password(&nsec)
        .map_err(|e| format!("cannot write to the keychain: {e}"))?;
    // Opened afresh: an in-memory stand-in would not have it.
    match load_from(&entry()?)? {
        Some(back) if back.public_key() == keys.public_key() => Ok(back.public_key()),
        Some(_) => Err("the keychain gave back a different key than was written".into()),
        None => Err("the key was written but cannot be read back".into()),
    }
}

fn load_from(entry: &Entry) -> Result<Option<Keys>, String> {
    match entry.get_password() {
        Ok(nsec) => parse(&nsec)
            .map(Some)
            .map_err(|_| "what is stored in the keychain is not a key".into()),
        Err(Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("cannot read the keychain: {e}")),
    }
}

fn clear_in(entry: &Entry) -> Result<(), String> {
    match entry.delete_credential() {
        Ok(()) | Err(Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("cannot remove the key from the keychain: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_an_nsec_or_hex_and_never_repeats_a_bad_one() {
        let keys = Keys::generate();
        let nsec = keys.secret_key().to_bech32().unwrap();
        let hex = keys.secret_key().to_secret_hex();
        for s in [&nsec, &hex, &format!("  {nsec}\n")] {
            assert_eq!(parse(s).unwrap().public_key(), keys.public_key());
        }
        // A public key is not a secret one.
        assert!(parse(&keys.public_key().to_bech32().unwrap()).is_err());
        assert!(parse("").is_err());
        let typo = &nsec[..nsec.len() - 1];
        assert!(!parse(typo).unwrap_err().contains(&typo[5..]));
    }

    /// Uses the real keychain, under a name of its own, so only on request:
    /// `cargo test key -- --ignored`. `keyring` falls back to a store in
    /// memory when no backend is built in, which this would catch.
    #[test]
    #[ignore]
    fn round_trip_through_the_real_keychain() {
        const NAME: &str = "nwave-self-test";
        let entry = || Entry::new(SERVICE, NAME).map_err(|e| e.to_string());
        clear_in(&entry().unwrap()).unwrap();
        let keys = Keys::generate();
        let nsec = keys.secret_key().to_bech32().unwrap();

        assert_eq!(store_in(entry, &nsec).unwrap(), keys.public_key());
        // Ask the system itself, which would not know of a store in memory.
        #[cfg(target_os = "macos")]
        {
            let out = std::process::Command::new("security")
                .args(["find-generic-password", "-s", SERVICE, "-a", NAME])
                .output()
                .unwrap();
            assert!(out.status.success(), "not in the real keychain");
        }
        #[cfg(target_os = "linux")]
        {
            let out = std::process::Command::new("gdbus")
                .args(["call", "--session", "--dest", "org.freedesktop.secrets"])
                .args(["--object-path", "/org/freedesktop/secrets"])
                .args(["--method", "org.freedesktop.Secret.Service.SearchItems"])
                .arg(format!("{{'service':'{SERVICE}','username':'{NAME}'}}"))
                .output()
                .unwrap();
            let found = String::from_utf8_lossy(&out.stdout);
            assert!(found.contains("/collection/"), "not in the real keychain");
        }

        // A second key is refused, and the first is still there.
        let other = Keys::generate().secret_key().to_secret_hex();
        assert!(store_in(entry, &other).unwrap_err().contains("already"));
        let held = load_from(&entry().unwrap()).unwrap().unwrap();
        assert_eq!(held.public_key(), keys.public_key());

        // Something there that is not a key is an error, not "no key".
        entry().unwrap().set_password("nonsense").unwrap();
        assert!(load_from(&entry().unwrap()).is_err());
        assert!(store_in(entry, &nsec).is_err());

        clear_in(&entry().unwrap()).unwrap();
        assert!(load_from(&entry().unwrap()).unwrap().is_none());
    }
}
