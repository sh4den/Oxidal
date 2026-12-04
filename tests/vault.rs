use super::*;

const FAST: Cost = Cost {
    memory_kib: 64,
    passes: 1,
    lanes: 1,
};

fn secret(value: &str) -> SecretString {
    SecretString::from(value)
}

#[test]
fn sealed_secrets_open_only_with_the_same_key_and_context() {
    let key = Key::generate().unwrap();
    let sealed = key.seal(b"a", b"hunter2").unwrap();

    assert_eq!(key.open(b"a", &sealed).unwrap().as_slice(), b"hunter2");
    assert!(key.open(b"b", &sealed).is_none());
    assert!(Key::generate().unwrap().open(b"a", &sealed).is_none());
    assert_ne!(sealed, key.seal(b"a", b"hunter2").unwrap());
}

#[test]
fn tampered_or_truncated_secrets_are_rejected() {
    let key = Key::generate().unwrap();
    let sealed = key.seal(b"a", b"hunter2").unwrap();
    for index in 0..sealed.len() {
        let mut changed = sealed.clone();
        changed[index] ^= 1;
        assert!(key.open(b"a", &changed).is_none(), "byte {index}");
        assert!(key.open(b"a", &sealed[..index]).is_none(), "length {index}");
    }
}

#[test]
fn sealed_secrets_are_never_valid_text() {
    let sealed = Key::generate().unwrap().seal(b"a", b"x").unwrap();
    assert!(std::str::from_utf8(&sealed).is_err());
    assert!(String::from_utf16(&[u16::from_le_bytes([sealed[0], sealed[1]])]).is_err());
}

#[test]
fn the_master_password_unwraps_the_key() {
    let key = Key::generate().unwrap();
    let wrapped = key.wrap_with(&secret("caf\u{e9} password"), FAST).unwrap();

    let same = Key::unwrap(&wrapped, &secret("cafe\u{301} password")).unwrap();
    assert_eq!(*same.0, *key.0);
    assert!(Key::unwrap(&wrapped, &secret("wrong")).is_err());
}

#[test]
fn damaged_headers_are_rejected() {
    let password = secret("password");
    let wrapped = Key::generate().unwrap().wrap_with(&password, FAST).unwrap();

    assert!(Key::unwrap(&wrapped[..10], &password).is_err());
    let mut huge = wrapped.clone();
    huge[..4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Key::unwrap(&huge, &password).is_err());
}

#[test]
fn the_default_cost_works() {
    let password = secret("password");
    let wrapped = Key::generate().unwrap().wrap(&password).unwrap();
    assert!(Key::unwrap(&wrapped, &password).is_ok());
}
