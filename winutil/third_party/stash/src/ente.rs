//! Exports from Ente Auth. An encrypted one is JSON around a list of setup links, sealed with
//! libsodium's secretstream under an Argon2id key.

use crate::otp::{self, BackupError, Import, base64_decode};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::array::Array;
use chacha20::{
    ChaCha20, R20, hchacha,
    cipher::{KeyIvInit, StreamCipher, StreamCipherSeek},
};
use poly1305::{Poly1305, universal_hash::{KeyInit, UniversalHash}};
use serde::Deserialize;
use zeroize::Zeroizing;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Export {
    version: u32,
    kdf_params: Kdf,
    encrypted_data: String,
    encryption_nonce: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kdf {
    mem_limit: u64,
    ops_limit: u32,
    salt: String,
}

pub fn is_export(text: &str) -> bool {
    text.trim_start().starts_with('{') && serde_json::from_str::<Export>(text).is_ok()
}

/// Slow on purpose: Ente asks for up to a gigabyte of memory and several passes over it.
pub fn import(text: &str, password: Option<&str>) -> Result<Import, BackupError> {
    let unreadable = || BackupError::Unreadable;
    let export: Export = serde_json::from_str(text).map_err(|_| unreadable())?;
    let password = password.ok_or(BackupError::NeedsPassword)?;
    let (memory, passes) = (export.kdf_params.mem_limit / 1024, export.kdf_params.ops_limit);
    // A made-up file mustn't be able to tie up the whole machine.
    if export.version != 1 || memory > 1024 * 1024 || passes > 64 {
        return Err(unreadable());
    }
    let salt = base64_decode(&export.kdf_params.salt).ok_or_else(unreadable)?;
    let header = base64_decode(&export.encryption_nonce).and_then(|h| <[u8; 24]>::try_from(h).ok()).ok_or_else(unreadable)?;
    let sealed = base64_decode(&export.encrypted_data).filter(|s| s.len() >= 17).ok_or_else(unreadable)?;
    let mut key = Zeroizing::new([0u8; 32]);
    Params::new(memory as u32, passes, 1, Some(32))
        .and_then(|p| Argon2::new(Algorithm::Argon2id, Version::V0x13, p).hash_password_into(password.as_bytes(), &salt, &mut *key))
        .map_err(|_| unreadable())?;
    let plain = open_stream(&key, &header, sealed).ok_or(BackupError::WrongPassword)?;
    let links = std::str::from_utf8(&plain).map_err(|_| unreadable())?;
    if links.trim().is_empty() {
        return Ok(Import::default());
    }
    otp::import_text(links).map_err(|_| unreadable())
}

/// The first and only message of a `crypto_secretstream_xchacha20poly1305` stream.
fn open_stream(key: &[u8; 32], header: &[u8; 24], sealed: Vec<u8>) -> Option<Zeroizing<Vec<u8>>> {
    let key = hchacha::<R20>(&Array(*key), &Array::try_from(&header[..16]).ok()?);
    let mut nonce = [0u8; 12];
    nonce[0] = 1;
    nonce[4..].copy_from_slice(&header[16..]);
    let mut cipher = ChaCha20::new(&key, &nonce.into());

    let mut mac_key = [0u8; 32];
    cipher.apply_keystream(&mut mac_key);
    let (body, tag) = sealed.split_at(sealed.len() - 16);
    let (kind, text) = body.split_first()?;
    // The message kind travels alone in a block of its own, and is authenticated encrypted.
    let mut block = [0u8; 64];
    block[0] = *kind;
    cipher.seek(64u32);
    cipher.apply_keystream(&mut block);
    block[0] = *kind;

    let mut input = block.to_vec();
    input.extend_from_slice(text);
    // Padding as libsodium does it, which differs from the usual rounding up.
    input.resize(input.len() + (16usize.wrapping_sub(64).wrapping_add(text.len()) & 15), 0);
    input.extend_from_slice(&0u64.to_le_bytes());
    input.extend_from_slice(&(64 + text.len() as u64).to_le_bytes());
    let mut mac = Poly1305::new(&mac_key.into());
    // Only the very end may be short of a whole block, and Poly1305 treats that differently from padding.
    let (whole, rest) = input.split_at(input.len() / 16 * 16);
    let blocks: Vec<_> = whole.chunks_exact(16).map(|b| Array::try_from(b).unwrap()).collect();
    mac.update(&blocks);
    let expected = if rest.is_empty() { mac.finalize() } else { mac.compute_unpadded(rest) };
    let expected: [u8; 16] = expected.as_slice().try_into().ok()?;
    if expected.iter().zip(tag).fold(0, |all, (a, b)| all | (a ^ b)) != 0 {
        return None;
    }
    let mut plain = Zeroizing::new(text.to_vec());
    cipher.seek(128u32);
    cipher.apply_keystream(&mut plain);
    Some(plain)
}
