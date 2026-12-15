use domain_auth::oauth_secrets::{generate_secret, OAuthSecretKey, OAuthSecretPurpose};

#[test]
fn secrets_are_opaque_and_distinct() {
    let first = generate_secret().unwrap();
    let second = generate_secret().unwrap();
    assert_eq!(first.len(), 43);
    assert!(first
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
    assert_ne!(first, second);
}

#[test]
fn key_must_be_strong_and_separate_from_existing_keys() {
    let key = b"12345678901234567890123456789012";
    assert!(OAuthSecretKey::new(b"short", b"legacy", b"gotrue").is_err());
    assert!(OAuthSecretKey::new(key, key, b"gotrue").is_err());
    assert!(OAuthSecretKey::new(key, b"legacy", key).is_err());
    assert!(OAuthSecretKey::new(key, b"legacy", b"gotrue").is_ok());
}

#[test]
fn hashes_are_keyed_and_change_on_rotation() {
    let old =
        OAuthSecretKey::new(b"12345678901234567890123456789012", b"legacy", b"gotrue").unwrap();
    let new =
        OAuthSecretKey::new(b"abcdefghijklmnopqrstuvwxyz123456", b"legacy", b"gotrue").unwrap();
    let secret = generate_secret().unwrap();
    let hash = old.hash(OAuthSecretPurpose::AccessToken, &secret);
    assert_eq!(hash, old.hash(OAuthSecretPurpose::AccessToken, &secret));
    assert_ne!(hash, old.hash(OAuthSecretPurpose::AccessToken, "other"));
    assert_ne!(hash, new.hash(OAuthSecretPurpose::AccessToken, &secret));
    assert_ne!(hash, old.hash(OAuthSecretPurpose::RefreshToken, &secret));
    assert_ne!(hash.as_slice(), secret.as_bytes());
}
