use anyhow::{anyhow, bail};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead as _, Payload};
use chacha20poly1305::{KeyInit as _, XChaCha20Poly1305, XNonce};
use secrecy::{ExposeSecret as _, SecretString};
use subtle::ConstantTimeEq as _;
use unicode_normalization::UnicodeNormalization as _;
use zeroize::Zeroizing;

use crate::security::locked::LockedBytes;

// Invalid as both UTF-8 and UTF-16LE, so no plain password can start with it.
const MAGIC: [u8; 5] = [0xFF, 0xDC, b'O', b'X', 1];
// Read as a version 1 memory cost it is far above MAX_COST, so the formats can't be confused.
const WRAP_MAGIC: [u8; 4] = [b'O', b'X', b'K', 2];
const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;
const SALT_LEN: usize = 16;
const COST_LEN: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Cost {
    memory_kib: u32,
    passes: u32,
    lanes: u32,
}

const COST: Cost = Cost {
    memory_kib: 256 * 1024,
    passes: 3,
    lanes: 4,
};
const MAX_COST: Cost = Cost {
    memory_kib: 1024 * 1024,
    passes: 16,
    lanes: 16,
};

impl Cost {
    fn to_bytes(self) -> impl Iterator<Item = u8> {
        [self.memory_kib, self.passes, self.lanes]
            .into_iter()
            .flat_map(u32::to_le_bytes)
    }

    fn parse(bytes: &[u8]) -> Option<Self> {
        let number = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
        let cost = Cost {
            memory_kib: number(0)?,
            passes: number(4)?,
            lanes: number(8)?,
        };
        (cost.memory_kib <= MAX_COST.memory_kib
            && cost.passes <= MAX_COST.passes
            && cost.lanes <= MAX_COST.lanes)
            .then_some(cost)
    }

    fn below(self, other: Cost) -> bool {
        self.memory_kib < other.memory_kib || self.passes < other.passes
    }
}

pub struct Key(LockedBytes);

pub struct Unwrapped {
    pub key: Key,
    pub outdated: bool,
}

fn random<const N: usize>() -> anyhow::Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|err| anyhow!("No secure randomness: {err}"))?;
    Ok(bytes)
}

fn stretch<const N: usize>(
    password: &SecretString,
    salt: &[u8],
    cost: Cost,
) -> anyhow::Result<Zeroizing<[u8; N]>> {
    let password: Zeroizing<String> = Zeroizing::new(password.expose_secret().nfkc().collect());
    let params = Params::new(cost.memory_kib, cost.passes, cost.lanes, Some(N))
        .map_err(|err| anyhow!("{err}"))?;
    let mut out = Zeroizing::new([0; N]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut *out)
        .map_err(|err| anyhow!("{err}"))?;
    Ok(out)
}

// One Argon2 call yields the key that wraps the data key and a commitment to it, so a
// crafted blob can't decrypt under several passwords and act as a guessing oracle.
fn stretch_committed(
    password: &SecretString,
    salt: &[u8],
    cost: Cost,
) -> anyhow::Result<(Key, [u8; KEY_LEN])> {
    let out = stretch::<{ 2 * KEY_LEN }>(password, salt, cost)?;
    let (key, commitment) = out.split_at(KEY_LEN);
    Ok((Key::from_slice(key)?, commitment.try_into()?))
}

fn damaged() -> anyhow::Error {
    anyhow!("The master password data is damaged")
}

impl Key {
    pub fn generate() -> anyhow::Result<Self> {
        let mut key = LockedBytes::new(KEY_LEN)?;
        getrandom::fill(key.as_mut_slice())
            .map_err(|err| anyhow!("No secure randomness: {err}"))?;
        Ok(Self(key))
    }

    fn from_slice(bytes: &[u8]) -> anyhow::Result<Self> {
        let mut key = LockedBytes::new(KEY_LEN)?;
        key.as_mut_slice().copy_from_slice(bytes);
        Ok(Self(key))
    }

    fn bytes(&self) -> &[u8; KEY_LEN] {
        self.0
            .as_slice()
            .try_into()
            .expect("a key is always KEY_LEN bytes")
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new(self.bytes().into())
    }

    pub fn seal(&self, context: &[u8], plain: &[u8]) -> anyhow::Result<Vec<u8>> {
        let nonce: [u8; NONCE_LEN] = random()?;
        let payload = Payload {
            msg: plain,
            aad: context,
        };
        let sealed = self
            .cipher()
            .encrypt(&XNonce::from(nonce), payload)
            .map_err(|_| anyhow!("Encryption failed"))?;
        Ok([&MAGIC[..], &nonce, &sealed].concat())
    }

    pub fn open(&self, context: &[u8], sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
        let (nonce, msg) = sealed
            .strip_prefix(&MAGIC)?
            .split_first_chunk::<NONCE_LEN>()?;
        let payload = Payload { msg, aad: context };
        self.cipher()
            .decrypt(&XNonce::from(*nonce), payload)
            .ok()
            .map(Zeroizing::new)
    }

    pub fn wrap(&self, password: &SecretString) -> anyhow::Result<Vec<u8>> {
        self.wrap_with(password, COST)
    }

    fn wrap_with(&self, password: &SecretString, cost: Cost) -> anyhow::Result<Vec<u8>> {
        let salt: [u8; SALT_LEN] = random()?;
        let (wrapping, commitment) = stretch_committed(password, &salt, cost)?;
        let mut out = WRAP_MAGIC.to_vec();
        out.extend(cost.to_bytes());
        out.extend(salt);
        out.extend(commitment);
        let sealed = wrapping.seal(&out, self.bytes())?;
        out.extend(sealed);
        Ok(out)
    }

    pub fn unwrap(wrapped: &[u8], password: &SecretString) -> anyhow::Result<Unwrapped> {
        Self::unwrap_with(wrapped, password, COST)
    }

    fn unwrap_with(
        wrapped: &[u8],
        password: &SecretString,
        current: Cost,
    ) -> anyhow::Result<Unwrapped> {
        let committed = wrapped.starts_with(&WRAP_MAGIC);
        let fields_at = if committed { WRAP_MAGIC.len() } else { 0 };
        let commitment_len = if committed { KEY_LEN } else { 0 };
        let header_len = fields_at + COST_LEN + SALT_LEN + commitment_len;
        let (header, sealed) = wrapped.split_at_checked(header_len).ok_or_else(damaged)?;
        let fields = &header[fields_at..];
        let cost = Cost::parse(fields).ok_or_else(damaged)?;
        let salt = &fields[COST_LEN..COST_LEN + SALT_LEN];

        let wrapping = if committed {
            let (wrapping, commitment) = stretch_committed(password, salt, cost)?;
            if !bool::from(commitment.ct_eq(&fields[COST_LEN + SALT_LEN..])) {
                bail!("Wrong master password");
            }
            wrapping
        } else {
            Self::from_slice(&*stretch::<KEY_LEN>(password, salt, cost)?)?
        };
        let key = wrapping.open(header, sealed).ok_or_else(|| {
            if committed {
                damaged()
            } else {
                anyhow!("Wrong master password")
            }
        })?;
        if key.len() != KEY_LEN {
            return Err(damaged());
        }
        Ok(Unwrapped {
            key: Self::from_slice(&key)?,
            outdated: !committed || cost.below(current),
        })
    }
}

#[cfg(test)]
#[path = "../../tests/security/vault.rs"]
mod tests;
