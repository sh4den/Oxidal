use anyhow::{anyhow, bail};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead as _, Payload};
use chacha20poly1305::{KeyInit as _, XChaCha20Poly1305, XNonce};
use secrecy::{ExposeSecret as _, SecretString};
use unicode_normalization::UnicodeNormalization as _;
use zeroize::Zeroizing;

// Invalid as both UTF-8 and UTF-16LE, so no plain password can start with it.
const MAGIC: [u8; 5] = [0xFF, 0xDC, b'O', b'X', 1];
const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;
const SALT_LEN: usize = 16;
const HEADER_LEN: usize = 12 + SALT_LEN;

#[derive(Clone, Copy)]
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

pub struct Key(Zeroizing<[u8; KEY_LEN]>);

fn random<const N: usize>() -> anyhow::Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|err| anyhow!("No secure randomness: {err}"))?;
    Ok(bytes)
}

impl Key {
    pub fn generate() -> anyhow::Result<Self> {
        Ok(Self(Zeroizing::new(random()?)))
    }

    fn derive(password: &SecretString, salt: &[u8], cost: Cost) -> anyhow::Result<Self> {
        let password: Zeroizing<String> = Zeroizing::new(password.expose_secret().nfkc().collect());
        let params = Params::new(cost.memory_kib, cost.passes, cost.lanes, Some(KEY_LEN))
            .map_err(|err| anyhow!("{err}"))?;
        let mut key = Zeroizing::new([0; KEY_LEN]);
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(password.as_bytes(), salt, &mut *key)
            .map_err(|err| anyhow!("{err}"))?;
        Ok(Self(key))
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new((&*self.0).into())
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
        let mut out = Vec::new();
        for value in [cost.memory_kib, cost.passes, cost.lanes] {
            out.extend(value.to_le_bytes());
        }
        out.extend(salt);
        let sealed = Self::derive(password, &salt, cost)?.seal(&out, &*self.0)?;
        out.extend(sealed);
        Ok(out)
    }

    pub fn unwrap(wrapped: &[u8], password: &SecretString) -> anyhow::Result<Self> {
        let Some((header, sealed)) = wrapped.split_at_checked(HEADER_LEN) else {
            bail!("The master password data is damaged");
        };
        let number = |at: usize| {
            u32::from_le_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]])
        };
        let cost = Cost {
            memory_kib: number(0),
            passes: number(4),
            lanes: number(8),
        };
        if cost.memory_kib > MAX_COST.memory_kib
            || cost.passes > MAX_COST.passes
            || cost.lanes > MAX_COST.lanes
        {
            bail!("The master password data is damaged");
        }
        let key = Self::derive(password, &header[12..], cost)?
            .open(header, sealed)
            .ok_or_else(|| anyhow!("Wrong master password"))?;
        let mut bytes = Zeroizing::new([0; KEY_LEN]);
        if key.len() != KEY_LEN {
            bail!("The master password data is damaged");
        }
        bytes.copy_from_slice(&key);
        Ok(Self(bytes))
    }
}

#[cfg(test)]
#[path = "../tests/vault.rs"]
mod tests;
