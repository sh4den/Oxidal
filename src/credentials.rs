use std::sync::{Mutex, MutexGuard, PoisonError};

use anyhow::bail;
use keyring::{Entry, Error};
use secrecy::{ExposeSecret as _, SecretString};
use uuid::Uuid;
use zeroize::{Zeroize as _, Zeroizing};

use crate::vault::Key;

const SERVICE: &str = "Oxidal";
const MASTER_ACCOUNT: &str = "master-key";

static KEY: Mutex<Option<Key>> = Mutex::new(None);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Protection {
    Off,
    Locked,
    Unlocked,
}

fn key() -> MutexGuard<'static, Option<Key>> {
    KEY.lock().unwrap_or_else(PoisonError::into_inner)
}

fn accounts(id: Uuid) -> [String; 3] {
    [
        id.to_string(),
        format!("{id}:key-passphrase"),
        format!("{id}:proxy-password"),
    ]
}

fn all_accounts() -> impl Iterator<Item = String> {
    crate::session::load_sessions()
        .into_iter()
        .flat_map(|session| accounts(session.id))
}

fn entry(account: &str) -> keyring::Result<Entry> {
    Entry::new(SERVICE, account)
}

fn wrapped_key() -> keyring::Result<Option<Vec<u8>>> {
    match entry(MASTER_ACCOUNT)?.get_secret() {
        Ok(wrapped) => Ok(Some(wrapped)),
        Err(Error::NoEntry) => Ok(None),
        Err(err) => Err(err),
    }
}

fn write_sealed(entry: &Entry, account: &str, key: &Key, secret: &str) -> anyhow::Result<()> {
    Ok(entry.set_secret(&key.seal(account.as_bytes(), secret.as_bytes())?)?)
}

fn open_sealed(account: &str, key: &Key, sealed: &[u8]) -> Option<Zeroizing<String>> {
    let plain = key.open(account.as_bytes(), sealed)?;
    Some(Zeroizing::new(std::str::from_utf8(&plain).ok()?.to_owned()))
}

fn store(account: &str, secret: &SecretString) {
    let key = key();
    let Ok(entry) = entry(account) else { return };
    let secret = secret.expose_secret();
    if secret.is_empty() {
        let _ = entry.delete_credential();
        return;
    }
    match (wrapped_key(), key.as_ref()) {
        (Ok(None), _) => {
            let _ = entry.set_password(secret);
        }
        (Ok(Some(_)), Some(key)) => {
            let _ = write_sealed(&entry, account, key, secret);
        }
        _ => {}
    }
}

fn load(account: &str) -> Option<SecretString> {
    let key = key();
    let entry = entry(account).ok()?;
    match entry.get_password() {
        Ok(mut raw) => {
            if let Some(key) = key.as_ref()
                && matches!(wrapped_key(), Ok(Some(_)))
            {
                let _ = write_sealed(&entry, account, key, &raw);
            }
            let secret = SecretString::from(raw.as_str());
            raw.zeroize();
            Some(secret)
        }
        Err(Error::BadEncoding(sealed)) => {
            let plain = open_sealed(account, key.as_ref()?, &sealed)?;
            Some(SecretString::from(plain.as_str()))
        }
        Err(_) => None,
    }
}

pub fn store_password(id: Uuid, password: &SecretString) {
    store(&accounts(id)[0], password);
}

pub fn load_password(id: Uuid) -> Option<SecretString> {
    load(&accounts(id)[0])
}

pub fn store_key_passphrase(id: Uuid, passphrase: &SecretString) {
    store(&accounts(id)[1], passphrase);
}

pub fn load_key_passphrase(id: Uuid) -> Option<SecretString> {
    load(&accounts(id)[1])
}

pub fn store_proxy_password(id: Uuid, password: &SecretString) {
    store(&accounts(id)[2], password);
}

pub fn load_proxy_password(id: Uuid) -> Option<SecretString> {
    load(&accounts(id)[2])
}

pub fn delete_password(id: Uuid) {
    for account in accounts(id) {
        if let Ok(entry) = entry(&account) {
            let _ = entry.delete_credential();
        }
    }
}

pub fn protection() -> Protection {
    let key = key();
    match wrapped_key() {
        Ok(Some(_)) if key.is_some() => Protection::Unlocked,
        Ok(Some(_)) => Protection::Locked,
        _ => Protection::Off,
    }
}

pub fn is_locked() -> bool {
    protection() == Protection::Locked
}

fn unwrap_key(password: &SecretString) -> anyhow::Result<Key> {
    match wrapped_key()? {
        Some(wrapped) => Key::unwrap(&wrapped, password),
        None => bail!("No master password is set"),
    }
}

pub fn unlock(password: &SecretString) -> anyhow::Result<()> {
    let unwrapped = unwrap_key(password)?;
    *key() = Some(unwrapped);
    Ok(())
}

pub fn set_master_password(password: &SecretString) -> anyhow::Result<()> {
    let new_key = Key::generate()?;
    let wrapped = new_key.wrap(password)?;

    let mut key = key();
    if wrapped_key()?.is_some() {
        bail!("A master password is already set");
    }
    entry(MASTER_ACCOUNT)?.set_secret(&wrapped)?;
    let new_key = key.insert(new_key);

    let mut failed = 0;
    for account in all_accounts() {
        let sealed = entry(&account).map_err(Into::into).and_then(|entry| {
            match entry.get_password().map(Zeroizing::new) {
                Ok(plain) => write_sealed(&entry, &account, new_key, &plain),
                Err(Error::NoEntry | Error::BadEncoding(_)) => Ok(()),
                Err(err) => Err(err.into()),
            }
        });
        failed += usize::from(sealed.is_err());
    }
    if failed > 0 {
        bail!(
            "The master password is set, but {failed} saved secrets aren't encrypted yet. \
             Each one is encrypted the next time you open its session."
        );
    }
    Ok(())
}

pub fn change_master_password(current: &SecretString, new: &SecretString) -> anyhow::Result<()> {
    let wrapped = unwrap_key(current)?.wrap(new)?;
    let _key = key();
    entry(MASTER_ACCOUNT)?.set_secret(&wrapped)?;
    Ok(())
}

pub fn remove_master_password(current: &SecretString) -> anyhow::Result<()> {
    let old_key = unwrap_key(current)?;
    let mut key = key();
    for account in all_accounts() {
        let entry = entry(&account)?;
        match entry.get_password().map(Zeroizing::new) {
            Err(Error::BadEncoding(sealed)) => {
                if let Some(plain) = open_sealed(&account, &old_key, &sealed) {
                    entry.set_password(&plain)?;
                }
            }
            Ok(_) | Err(Error::NoEntry) => {}
            Err(err) => return Err(err.into()),
        }
    }
    entry(MASTER_ACCOUNT)?.delete_credential()?;
    *key = None;
    Ok(())
}

pub fn forget_everything() -> anyhow::Result<()> {
    let mut key = key();
    for account in all_accounts() {
        match entry(&account)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => {}
            Err(err) => return Err(err.into()),
        }
    }
    entry(MASTER_ACCOUNT)?.delete_credential()?;
    *key = None;
    Ok(())
}
