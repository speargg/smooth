//! The few kinds of lock the readers share. Every one of them has limits: a made-up file can ask for any amount of work.

use aes::cipher::{BlockCipherDecrypt, BlockCipherEncrypt};
use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, Payload},
};
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use zeroize::Zeroizing;

pub type Key = Zeroizing<[u8; 32]>;

pub const TOO_MUCH_WORK: &str = "That file asks for far more work to unlock than any real one does, so it was left alone.";

/// How much memory gets read over in total, in KiB. This is around twenty seconds on an ordinary PC.
pub const MOST_WORK: u64 = 16 << 20;
pub const MOST_MEMORY: u64 = 2 << 20;

/// `None` if the settings make no sense or ask for too much.
pub fn argon2id(password: &str, salt: &[u8], kib: u64, passes: u64, lanes: u64) -> Option<Key> {
    if kib > MOST_MEMORY || passes.checked_mul(kib)? > MOST_WORK || lanes > 64 {
        return None;
    }
    let mut key = Key::default();
    let params = argon2::Params::new(kib as u32, passes as u32, lanes as u32, Some(32)).ok()?;
    argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut *key)
        .ok()?;
    Some(key)
}

pub fn pbkdf2(password: &str, salt: &[u8], rounds: u64) -> Option<Key> {
    let mut key = Key::default();
    pbkdf2::pbkdf2_hmac::<Sha256>(
        password.as_bytes(),
        salt,
        u32::try_from(rounds).ok().filter(|r| (1..=10_000_000).contains(r))?,
        &mut *key,
    );
    Some(key)
}

pub fn scrypt(password: &str, salt: &[u8], n: u64, r: u64, p: u64) -> Option<Key> {
    if !n.is_power_of_two() || r == 0 || p == 0 || r > 64 || p > 16 || n > 1 << 22 || n * r * p > 8 << 20 {
        return None;
    }
    let mut key = Key::default();
    let params = scrypt::Params::new(n.ilog2() as u8, r as u32, p as u32).ok()?;
    scrypt::scrypt(password.as_bytes(), salt, &params, &mut *key).ok()?;
    Some(key)
}

/// AES-256-GCM. `None` if the key is wrong or the data was changed.
pub fn open(key: &[u8], nonce: &[u8], sealed: &[u8], also: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let nonce = <[u8; 12]>::try_from(nonce).ok()?;
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    cipher.decrypt(&Nonce::from(nonce), Payload { msg: sealed, aad: also }).ok().map(Zeroizing::new)
}

/// AES-256-CBC with an HMAC over it, the way Bitwarden does it.
pub fn open_cbc(key: &Key, iv: &[u8], sealed: &[u8], mac: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    // HKDF's expand step, which for a single block is one HMAC.
    let stretch = |name: &[u8]| {
        let mut hash = Hmac::<Sha256>::new_from_slice(&**key).expect("HMAC takes any key length");
        hash.update(name);
        hash.update(&[1]);
        Zeroizing::new(<[u8; 32]>::from(hash.finalize().into_bytes()))
    };
    let mut check = Hmac::<Sha256>::new_from_slice(&*stretch(b"mac")).expect("HMAC takes any key length");
    check.update(iv);
    check.update(sealed);
    check.verify_slice(mac).ok()?;

    let cipher = aes::Aes256::new(&(*stretch(b"enc")).into());
    let mut before = <[u8; 16]>::try_from(iv).ok()?;
    let mut plain = Zeroizing::new(Vec::with_capacity(sealed.len()));
    if !sealed.len().is_multiple_of(16) {
        return None;
    }
    for sealed in sealed.chunks_exact(16) {
        let sealed = <[u8; 16]>::try_from(sealed).ok()?;
        let mut block = sealed.into();
        cipher.decrypt_block(&mut block);
        plain.extend(block.iter().zip(before).map(|(a, b)| a ^ b));
        before = sealed;
    }
    let padding = usize::from(*plain.last()?);
    if !(1..=16).contains(&padding) {
        return None;
    }
    let len = plain.len() - padding;
    plain.truncate(len);
    Some(plain)
}

/// A file in a zip locked the way WinZip and 7-Zip do it. `strength` is 1 to 3, for 128, 192 or 256 bits.
/// The outer `None` is a damaged file, the inner one a wrong password.
pub fn open_zip(password: &str, strength: u8, sealed: &[u8]) -> Option<Option<Zeroizing<Vec<u8>>>> {
    let size = match strength {
        1 => 16,
        2 => 24,
        3 => 32,
        _ => return None,
    };
    let (salt, rest) = sealed.split_at_checked(size / 2)?;
    let (check, rest) = rest.split_at_checked(2)?;
    let (body, mac) = rest.split_at_checked(rest.len().checked_sub(10)?)?;
    let mut keys = Zeroizing::new([0u8; 66]);
    let keys = &mut keys[..2 * size + 2];
    pbkdf2::pbkdf2_hmac::<sha1::Sha1>(password.as_bytes(), salt, 1000, keys);
    if keys[2 * size..] != *check {
        return Some(None);
    }
    let mut hash = Hmac::<sha1::Sha1>::new_from_slice(&keys[size..2 * size]).expect("HMAC takes any key length");
    hash.update(body);
    // The two check bytes let one wrong password in 65,536 through. This catches it, and damage too.
    if hash.verify_truncated_left(mac).is_err() {
        return Some(None);
    }
    let mut plain = Zeroizing::new(body.to_vec());
    macro_rules! run {
        ($cipher:ty) => {{
            let cipher = <$cipher>::new_from_slice(&keys[..size]).ok()?;
            for (count, chunk) in plain.chunks_mut(16).enumerate() {
                // The counter starts at 1 and runs backwards from how everyone else writes it.
                let mut block = (count as u128 + 1).to_le_bytes().into();
                cipher.encrypt_block(&mut block);
                chunk.iter_mut().zip(block).for_each(|(a, b)| *a ^= b);
            }
        }};
    }
    match strength {
        1 => run!(aes::Aes128),
        2 => run!(aes::Aes192),
        _ => run!(aes::Aes256),
    }
    Some(Some(plain))
}
