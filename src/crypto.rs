use aes::Aes128;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use cbc::cipher::{BlockDecryptMut, KeyIvInit, block_padding::Pkcs7, generic_array::GenericArray};

type Aes128CbcDec = cbc::Decryptor<Aes128>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    InvalidBase64,
    InvalidUtf8,
    InvalidHex,
    MalformedEnvelope,
    InvalidAes,
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::InvalidBase64 => "invalid base64 payload",
            Self::InvalidUtf8 => "payload is not valid UTF-8",
            Self::InvalidHex => "invalid hex payload",
            Self::MalformedEnvelope => "AES envelope is truncated",
            Self::InvalidAes => "AES key/IV length or padding is invalid",
        };
        f.write_str(text)
    }
}

impl std::error::Error for DecodeError {}

fn marker_end(input: &str) -> Option<usize> {
    let bytes = input.as_bytes();
    if bytes.len() < 10 {
        return None;
    }
    for i in 0..=bytes.len() - 10 {
        if bytes[i..i + 8]
            .iter()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_lowercase() || *b == b'0')
            && bytes[i + 8] == b'*'
            && bytes[i + 9] == b'*'
        {
            return Some(i + 10);
        }
    }
    None
}

fn pad_to_16(value: &[u8]) -> Vec<u8> {
    let mut out = value.to_vec();
    while out.len() < 16 {
        out.push(b'0');
    }
    out.truncate(16);
    out
}

fn hex_to_string(value: &str) -> Result<String, DecodeError> {
    let bytes = hex::decode(value).map_err(|_| DecodeError::InvalidHex)?;
    String::from_utf8(bytes).map_err(|_| DecodeError::InvalidUtf8)
}

/// Mirrors the original `ua`: optional base64 envelope followed by AES-128-CBC envelope.
pub fn decode_content(raw: &str) -> Result<String, DecodeError> {
    let mut content = raw.to_owned();
    if let Some(end) = marker_end(&content) {
        let payload: String = content[end..]
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '+' || *c == '/' || *c == '=')
            .collect();
        let bytes = BASE64.decode(payload.as_bytes()).map_err(|_| DecodeError::InvalidBase64)?;
        content = String::from_utf8(bytes).map_err(|_| DecodeError::InvalidUtf8)?;
    }
    if content.starts_with("2423") {
        decrypt_aes_bcb(&content)
    } else {
        Ok(content)
    }
}

/// Mirrors `decryptAesBCB`: `$#` / `#$` hex markers carry password and round count.
pub fn decrypt_aes_bcb(encrypted: &str) -> Result<String, DecodeError> {
    let chars: Vec<char> = encrypted.trim().chars().collect();
    let suffix_at = encrypted
        .find("2324")
        .ok_or(DecodeError::MalformedEnvelope)?;
    let head = suffix_at + 4;
    if chars.len() < head + 26 {
        return Err(DecodeError::MalformedEnvelope);
    }

    let pwd_mix: String = chars[..head].iter().collect();
    let round_hex: String = chars[chars.len() - 26..].iter().collect();
    let cipher_hex: String = chars[head..chars.len() - 26].iter().collect();
    let pwd_hex = &pwd_mix[4..pwd_mix.len().saturating_sub(4)];

    let round_text = hex_to_string(&round_hex)?;
    let password = hex_to_string(pwd_hex)?;
    let key = pad_to_16(password.as_bytes());
    let iv = pad_to_16(round_text.as_bytes());
    let ciphertext = hex::decode(cipher_hex).map_err(|_| DecodeError::InvalidHex)?;

    let decryptor = Aes128CbcDec::new(
        GenericArray::from_slice(&key),
        GenericArray::from_slice(&iv),
    );
    let mut buffer = ciphertext;
    let plaintext = decryptor
        .decrypt_padded_mut::<Pkcs7>(&mut buffer)
        .map_err(|_| DecodeError::InvalidAes)?
        .to_vec();
    String::from_utf8(plaintext).map_err(|_| DecodeError::InvalidUtf8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes::Aes128;
    use cbc::cipher::{BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};

    type Aes128CbcEnc = cbc::Encryptor<Aes128>;

    fn build_envelope(password: &str, rounds: &str, plaintext: &str) -> String {
        let key = pad_to_16(password.as_bytes());
        let iv = pad_to_16(rounds.as_bytes());
        let mut buf = vec![0u8; plaintext.len() + 16];
        buf[..plaintext.len()].copy_from_slice(plaintext.as_bytes());
        let ct = Aes128CbcEnc::new(GenericArray::from_slice(&key), GenericArray::from_slice(&iv))
            .encrypt_padded_mut::<Pkcs7>(&mut buf, plaintext.len())
            .unwrap()
            .to_vec();
        let mut out = hex::encode("$#");
        out.push_str(&hex::encode(password));
        out.push_str(&hex::encode("#$"));
        out.push_str(&hex::encode(ct));
        out.push_str(&hex::encode(rounds));
        out
    }

    #[test]
    fn round_trip_aes_envelope() {
        let envelope = build_envelope("secret", "0000000000003", "{\"sites\":[]}");
        assert_eq!(decrypt_aes_bcb(&envelope).unwrap(), "{\"sites\":[]}");
    }

    #[test]
    fn base64_envelope_is_removed() {
        let payload = BASE64.encode("https://example.test/x.json");
        let raw = format!("ABCDEFGH**{payload}");
        assert_eq!(decode_content(&raw).unwrap(), "https://example.test/x.json");
    }

    #[test]
    fn plain_content_is_untouched() {
        assert_eq!(decode_content("{\"sites\":[]}").unwrap(), "{\"sites\":[]}");
    }
}
