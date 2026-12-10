use super::*;

const FAST: Cost = Cost {
    memory_kib: 64,
    passes: 1,
    lanes: 1,
};

fn secret(value: &str) -> SecretString {
    SecretString::from(value)
}

fn wrap_v1(key: &Key, password: &SecretString) -> Vec<u8> {
    let mut out: Vec<u8> = FAST.to_bytes().collect();
    out.extend([7; SALT_LEN]);
    let wrapping =
        Key::from_slice(&*stretch::<KEY_LEN>(password, &out[COST_LEN..], FAST).unwrap()).unwrap();
    let sealed = wrapping.seal(&out, key.bytes()).unwrap();
    out.extend(sealed);
    out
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

    let same = Key::unwrap_with(&wrapped, &secret("cafe\u{301} password"), FAST).unwrap();
    assert_eq!(same.key.bytes(), key.bytes());
    assert!(!same.outdated);
    assert!(Key::unwrap_with(&wrapped, &secret("wrong"), FAST).is_err());
}

#[test]
fn every_byte_of_a_wrapped_key_is_authenticated() {
    let password = secret("password");
    let wrapped = Key::generate().unwrap().wrap_with(&password, FAST).unwrap();
    for index in 0..wrapped.len() {
        let mut changed = wrapped.clone();
        changed[index] ^= 1;
        assert!(
            Key::unwrap_with(&changed, &password, FAST).is_err(),
            "byte {index}"
        );
    }
}

#[test]
fn damaged_headers_are_rejected() {
    let password = secret("password");
    let wrapped = Key::generate().unwrap().wrap_with(&password, FAST).unwrap();

    for length in [0, 3, 10, 40] {
        assert!(Key::unwrap(&wrapped[..length], &password).is_err());
    }
    let mut huge = wrapped.clone();
    huge[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Key::unwrap(&huge, &password).is_err());
}

#[test]
fn version_one_keys_still_unwrap_and_ask_for_an_upgrade() {
    let key = Key::generate().unwrap();
    let password = secret("password");
    let wrapped = wrap_v1(&key, &password);

    let unwrapped = Key::unwrap_with(&wrapped, &password, FAST).unwrap();
    assert_eq!(unwrapped.key.bytes(), key.bytes());
    assert!(unwrapped.outdated);
    assert!(Key::unwrap_with(&wrapped, &secret("wrong"), FAST).is_err());
}

#[test]
fn a_cheaper_cost_than_the_current_one_asks_for_an_upgrade() {
    let password = secret("password");
    let wrapped = Key::generate().unwrap().wrap_with(&password, FAST).unwrap();
    let stronger = Cost { passes: 2, ..FAST };
    assert!(
        Key::unwrap_with(&wrapped, &password, stronger)
            .unwrap()
            .outdated
    );
}

#[test]
fn the_default_cost_works() {
    let password = secret("password");
    let wrapped = Key::generate().unwrap().wrap(&password).unwrap();
    let unwrapped = Key::unwrap(&wrapped, &password).unwrap();
    assert!(!unwrapped.outdated);
}
