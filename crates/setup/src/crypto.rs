//! Huellas SHA-256 y firma ECDSA P-256, con lo que ya trae Windows.

use std::{
    fs::File,
    io::{Read, Seek},
};
use windows_sys::Win32::Security::Cryptography::*;

pub fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    let mut h = [0u8; 32];
    let n = u32::try_from(data.len()).ok()?;
    // SAFETY: punteros y longitudes de buffers vivos.
    let r = unsafe {
        BCryptHash(BCRYPT_SHA256_ALG_HANDLE, std::ptr::null_mut(), 0, data.as_ptr().cast_mut(), n, h.as_mut_ptr(), 32)
    };
    (r == 0).then_some(h)
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// Tamaño y huella de un archivo abierto. Lo deja al principio.
pub fn file_is(mut f: &File, size: u64, want: &str) -> bool {
    let mut data = vec![];
    f.take(size + 1).read_to_end(&mut data).is_ok()
        && data.len() as u64 == size
        && sha256(&data).is_some_and(|h| hex(&h).eq_ignore_ascii_case(want))
        && f.rewind().is_ok()
}

/// `key`: las coordenadas X e Y. `signature`: r y s. 64 bytes cada una.
pub fn signed(data: &[u8], key: &[u8; 64], signature: &[u8]) -> bool {
    let Some(h) = sha256(data).filter(|_| signature.len() == 64) else { return false };
    let mut blob = Vec::with_capacity(72);
    blob.extend(BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
    blob.extend(32u32.to_le_bytes());
    blob.extend(key);
    let mut k = std::ptr::null_mut();
    // SAFETY: buffers vivos con sus longitudes; la clave se libera si se ha creado.
    unsafe {
        if BCryptImportKeyPair(
            BCRYPT_ECDSA_P256_ALG_HANDLE,
            std::ptr::null_mut(),
            BCRYPT_ECCPUBLIC_BLOB,
            &mut k,
            blob.as_ptr(),
            blob.len() as u32,
            0,
        ) != 0
        {
            return false;
        }
        let r = BCryptVerifySignature(k, std::ptr::null(), h.as_ptr(), 32, signature.as_ptr(), 64, 0);
        BCryptDestroyKey(k);
        r == 0
    }
}

#[cfg(test)]
pub mod test {
    use super::*;

    /// Clave de usar y tirar y la firma de esos datos.
    pub fn sign(data: &[u8]) -> ([u8; 64], Vec<u8>) {
        let (mut k, mut blob, mut sig, mut n) = (std::ptr::null_mut(), [0u8; 72], vec![0u8; 64], 0);
        let h = sha256(data).unwrap();
        // SAFETY: buffers vivos con sus longitudes.
        unsafe {
            assert_eq!(BCryptGenerateKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, &mut k, 256, 0), 0);
            assert_eq!(BCryptFinalizeKeyPair(k, 0), 0);
            let null = std::ptr::null_mut();
            assert_eq!(BCryptExportKey(k, null, BCRYPT_ECCPUBLIC_BLOB, blob.as_mut_ptr(), 72, &mut n, 0), 0);
            assert_eq!(BCryptSignHash(k, std::ptr::null(), h.as_ptr(), 32, sig.as_mut_ptr(), 64, &mut n, 0), 0);
            BCryptDestroyKey(k);
        }
        (blob[8..].try_into().unwrap(), sig)
    }

    #[test]
    fn only_the_right_signature_is_accepted() {
        let (key, mut sig) = sign(b"hola");
        assert!(signed(b"hola", &key, &sig));
        assert!(!signed(b"holA", &key, &sig) && !signed(b"hola", &key, &sig[..63]) && !signed(b"hola", &key, &[]));
        assert!(!signed(b"hola", &sign(b"hola").0, &sig), "de otra clave");
        sig[10] ^= 1;
        assert!(!signed(b"hola", &key, &sig) && !signed(b"hola", &[0; 64], &sig));
        assert_eq!(hex(&sha256(b"").unwrap())[..8], *"e3b0c442");
    }
}
