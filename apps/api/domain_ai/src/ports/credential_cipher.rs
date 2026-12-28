use secret_crypto::SealedSecret;

use crate::domain::error::AiError;

/// Sealing seam for the stored provider credential. Implementations never fall back to plaintext.
pub trait CredentialCipher: Send + Sync {
    /// Seals the provider API key under the active key with the provider-settings context.
    fn seal(&self, plaintext: &[u8]) -> Result<SealedSecret, AiError>;

    /// Opens a stored credential using its recorded key id and algorithm version.
    fn open(&self, sealed: &SealedSecret) -> Result<Vec<u8>, AiError>;
}
