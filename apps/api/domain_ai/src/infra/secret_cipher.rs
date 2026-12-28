use secret_crypto::{KeyRing, SealedSecret};

use crate::{
    domain::{error::AiError, settings::AI_PROVIDER_KEY_CONTEXT},
    ports::CredentialCipher,
};

/// Credential cipher backed by the reusable `secret_crypto` key ring.
#[derive(Debug)]
pub struct SecretCryptoCipher {
    key_ring: KeyRing,
}

impl SecretCryptoCipher {
    pub fn new(key_ring: KeyRing) -> Self {
        Self { key_ring }
    }
}

impl CredentialCipher for SecretCryptoCipher {
    fn seal(&self, plaintext: &[u8]) -> Result<SealedSecret, AiError> {
        self.key_ring
            .seal(AI_PROVIDER_KEY_CONTEXT, plaintext)
            .map_err(|_| AiError::KeyUnavailable)
    }

    fn open(&self, sealed: &SealedSecret) -> Result<Vec<u8>, AiError> {
        self.key_ring
            .open(AI_PROVIDER_KEY_CONTEXT, sealed)
            .map_err(|_| AiError::CredentialUnreadable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY_A: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
    const KEY_B: &str = "Hx4dHBsaGRgXFhUUExIREA8ODQwLCgkIBwYFBAMCAQA=";

    fn ring(active: (&str, &str), previous: Option<(&str, &str)>) -> KeyRing {
        let active = secret_crypto::MasterKey::from_base64(active.0, active.1).expect("active");
        let previous =
            previous.map(|(id, b64)| secret_crypto::MasterKey::from_base64(id, b64).expect("prev"));
        KeyRing::new(active, previous).expect("ring")
    }

    #[test]
    fn seal_and_open_round_trip_with_active_key() {
        let cipher = SecretCryptoCipher::new(ring(("key-a", KEY_A), None));
        let sealed = cipher.seal(b"sk-provider-key").expect("seal");
        assert_eq!(sealed.key_id, "key-a");
        assert_eq!(sealed.alg_version, secret_crypto::ALG_VERSION);
        assert!(!sealed.ciphertext_base64.contains("sk-provider-key"));
        assert_eq!(cipher.open(&sealed).expect("open"), b"sk-provider-key");
    }

    #[test]
    fn open_uses_previous_key_during_rotation() {
        let old_cipher = SecretCryptoCipher::new(ring(("key-old", KEY_A), None));
        let old_sealed = old_cipher.seal(b"old-secret").expect("seal");
        let rotated_cipher =
            SecretCryptoCipher::new(ring(("key-new", KEY_B), Some(("key-old", KEY_A))));
        assert_eq!(
            rotated_cipher.open(&old_sealed).expect("previous opens"),
            b"old-secret"
        );
        let new_sealed = rotated_cipher.seal(b"new-secret").expect("seal");
        assert_eq!(new_sealed.key_id, "key-new");
    }

    #[test]
    fn unknown_key_and_tampering_fail_closed_without_plaintext() {
        let cipher = SecretCryptoCipher::new(ring(("key-a", KEY_A), None));
        let sealed = cipher.seal(b"secret").expect("seal");
        let unknown = SealedSecret {
            key_id: "key-other".into(),
            ..sealed.clone()
        };
        assert_eq!(cipher.open(&unknown), Err(AiError::CredentialUnreadable));

        let other = SecretCryptoCipher::new(ring(("key-a", KEY_B), None));
        assert_eq!(other.open(&sealed), Err(AiError::CredentialUnreadable));

        let mut bytes = sealed.ciphertext_base64.into_bytes();
        bytes[0] = if bytes[0] == b'A' { b'B' } else { b'A' };
        let tampered = SealedSecret {
            ciphertext_base64: String::from_utf8(bytes).expect("utf8"),
            ..sealed
        };
        assert_eq!(cipher.open(&tampered), Err(AiError::CredentialUnreadable));
    }
}
