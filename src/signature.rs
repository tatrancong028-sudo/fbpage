use hmac::{Hmac, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

pub fn sign(secret: &str, body: &[u8]) -> String {
    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).expect("hmac accepts any key length");
    mac.update(body);
    let digest = mac.finalize().into_bytes();
    format!("sha256={}", hex::encode(digest))
}

pub fn signatures_match(secret: &str, body: &[u8], header: &str) -> bool {
    if secret.is_empty() || header.is_empty() {
        return false;
    }
    let Some(hex_part) = header.trim().strip_prefix("sha256=") else {
        return false;
    };
    let presented = format!("sha256={}", hex_part.to_ascii_lowercase());
    let expected = sign(secret, body);
    constant_time_eq(expected.as_bytes(), presented.as_bytes())
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_its_own_signature_and_rejects_tampering() {
        let body = br#"{"object":"page"}"#;
        let header = sign("topsecret", body);
        assert!(signatures_match("topsecret", body, &header));
        assert!(signatures_match(
            "topsecret",
            body,
            &header.to_uppercase().replacen("SHA256=", "sha256=", 1)
        ));
        assert!(!signatures_match("topsecret", b"other", &header));
        assert!(!signatures_match("other", body, &header));
        assert!(!signatures_match("", body, &header));
        assert!(!signatures_match("topsecret", body, ""));
        assert!(!signatures_match("topsecret", body, "sha1=abcd"));
    }
}
