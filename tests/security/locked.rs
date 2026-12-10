use super::*;

#[test]
fn locked_bytes_start_zeroed_and_keep_what_is_written() {
    let mut bytes = LockedBytes::new(100).unwrap();
    assert_eq!(bytes.as_slice(), &[0; 100][..]);
    bytes.as_mut_slice().copy_from_slice(&[7; 100]);
    assert_eq!(bytes.as_slice(), &[7; 100][..]);
}

#[test]
fn locked_bytes_span_several_pages() {
    let len = 3 * os::page_size() + 1;
    let mut bytes = LockedBytes::new(len).unwrap();
    bytes.as_mut_slice().fill(1);
    assert!(bytes.as_slice().iter().all(|&byte| byte == 1));
}
