//! Шифрование API-ключей через Windows DPAPI. Расшифровать их может только та же
//! учётная запись Windows. Копия базы без неё ключей не раскрывает.

use base64::{engine::general_purpose::STANDARD, Engine};

const PREFIX: &str = "dpapi:";

pub fn is_protected(stored: &str) -> bool {
    stored.starts_with(PREFIX)
}

/// Шифрует ключ и проверяет, что он читается обратно.
pub fn protect(key: &str) -> Result<String, String> {
    if key.is_empty() || !platform::AVAILABLE {
        return Ok(key.to_owned());
    }
    let stored = format!(
        "{PREFIX}{}",
        STANDARD.encode(platform::encrypt(key.as_bytes())?)
    );
    if reveal(&stored)? != key {
        return Err("Проверка зашифрованного ключа не прошла.".into());
    }
    Ok(stored)
}

/// Возвращает ключ. Значения прежних версий хранились без шифрования и читаются как есть.
pub fn reveal(stored: &str) -> Result<String, String> {
    let Some(encoded) = stored.strip_prefix(PREFIX) else {
        return Ok(stored.to_owned());
    };
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|e| format!("Запись ключа повреждена: {e}"))?;
    String::from_utf8(platform::decrypt(&bytes)?)
        .map_err(|e| format!("Запись ключа повреждена: {e}"))
}

#[cfg(windows)]
mod platform {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    pub const AVAILABLE: bool = true;

    pub fn encrypt(data: &[u8]) -> Result<Vec<u8>, String> {
        call(data, true).map_err(|e| format!("Windows не смогла зашифровать ключ: {e}"))
    }

    pub fn decrypt(data: &[u8]) -> Result<Vec<u8>, String> {
        call(data, false).map_err(|e| format!("Windows не смогла расшифровать ключ: {e}"))
    }

    fn call(data: &[u8], encrypt: bool) -> std::io::Result<Vec<u8>> {
        use std::ptr::{null, null_mut};
        let input = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(data.len()).map_err(std::io::Error::other)?,
            pbData: data.as_ptr().cast_mut(),
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: null_mut(),
        };
        let flags = CRYPTPROTECT_UI_FORBIDDEN;
        // SAFETY: input указывает на data, живой до конца вызова, и функции его не изменяют.
        // При успехе output указывает на cbData байт, которые освобождаются через LocalFree.
        unsafe {
            let ok = if encrypt {
                CryptProtectData(&input, null(), null(), null(), null(), flags, &mut output)
            } else {
                CryptUnprotectData(
                    &input,
                    null_mut(),
                    null(),
                    null(),
                    null(),
                    flags,
                    &mut output,
                )
            };
            if ok == 0 {
                return Err(std::io::Error::last_os_error());
            }
            let bytes = if output.cbData == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec()
            };
            LocalFree(output.pbData.cast());
            Ok(bytes)
        }
    }
}

/// Jesse выпускается только для Windows. При разработке на других системах ключ не шифруется.
#[cfg(all(not(windows), not(test)))]
mod platform {
    pub const AVAILABLE: bool = false;

    pub fn encrypt(_: &[u8]) -> Result<Vec<u8>, String> {
        Err("Шифрование ключей доступно только в Windows.".into())
    }

    pub fn decrypt(_: &[u8]) -> Result<Vec<u8>, String> {
        Err("Шифрование ключей доступно только в Windows.".into())
    }
}

/// Обратимая замена DPAPI, чтобы проверять перенос ключей на любой системе.
#[cfg(all(not(windows), test))]
mod platform {
    pub const AVAILABLE: bool = true;

    pub fn encrypt(data: &[u8]) -> Result<Vec<u8>, String> {
        Ok([b"test", data].concat().iter().map(|b| b ^ 0x5a).collect())
    }

    pub fn decrypt(data: &[u8]) -> Result<Vec<u8>, String> {
        let data: Vec<u8> = data.iter().map(|b| b ^ 0x5a).collect();
        data.strip_prefix(b"test")
            .map(<[u8]>::to_vec)
            .ok_or_else(|| "Чужой ключ".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_legacy_values() {
        let stored = protect("sk-ключ").unwrap();
        assert!(is_protected(&stored) && !stored.contains("sk-"));
        assert_eq!(reveal(&stored).unwrap(), "sk-ключ");
        assert_eq!(reveal("sk-old").unwrap(), "sk-old");
        assert_eq!(protect("").unwrap(), "");
        assert!(reveal("dpapi:AAAA").is_err());
        assert!(reveal("dpapi:?").is_err());
    }
}
