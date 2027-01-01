//! Security.framework generates the key and signs the certificate. macOS
//! exports RSA keys as PKCS#1. Only the X.509 / PKCS#8 wrapping is done here.
use security_framework::key::{Algorithm, GenerateKeyOptions, KeyType, SecKey};

const RSA: &[u8] = b"\x30\x0d\x06\x09\x2a\x86\x48\x86\xf7\x0d\x01\x01\x01\x05\x00";
const SIGNATURE: &[u8] = b"\x30\x0d\x06\x09\x2a\x86\x48\x86\xf7\x0d\x01\x01\x0b\x05\x00";

fn der(tag: u8, parts: &[&[u8]]) -> Vec<u8> {
    let n: usize = parts.iter().map(|p| p.len()).sum();
    let mut result = Vec::with_capacity(n + 4);
    result.push(tag);
    if n < 128 {
        result.push(n as u8);
    } else if n < 256 {
        result.extend([0x81, n as u8]);
    } else {
        result.push(0x82);
        result.extend((n as u16).to_be_bytes());
    }
    for p in parts {
        result.extend_from_slice(p);
    }
    result
}

pub(super) fn generate() -> Option<(Vec<u8>, Vec<u8>)> {
    let mut options = GenerateKeyOptions::default();
    options.set_key_type(KeyType::rsa()).set_size_in_bits(2048);
    let key = SecKey::new(&options).ok()?;
    let public = key.public_key()?.external_representation()?;
    let private = key.external_representation()?;
    let pkcs8 = der(0x30, &[b"\x02\x01\x00", RSA, &der(4, &[private.bytes()])]);
    let spki = der(0x30, &[RSA, &der(3, &[&[0], public.bytes()])]);
    let mut serial = *uuid::Uuid::new_v4().as_bytes();
    serial[0] = (serial[0] & 0x7f) | 1;
    let now = chrono::Utc::now();
    let date = |days| {
        let when = now + chrono::TimeDelta::days(days);
        der(0x17, &[when.format("%y%m%d%H%M%SZ").to_string().as_bytes()])
    };
    let validity = der(0x30, &[&date(-1), &date(365)]);
    let tbs = der(
        0x30,
        &[
            b"\xa0\x03\x02\x01\x02",
            &der(2, &[&serial]),
            SIGNATURE,
            super::NAME,
            &validity,
            super::NAME,
            &spki,
        ],
    );
    let signature = key
        .create_signature(Algorithm::RSASignatureMessagePKCS1v15SHA256, &tbs)
        .ok()?;
    let certificate = der(0x30, &[&tbs, SIGNATURE, &der(3, &[&[0], &signature])]);
    Some((certificate, pkcs8))
}
