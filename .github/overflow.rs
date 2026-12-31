
#[test]
fn the_65th_origin_and_later_return_515_without_replacing_the_first() {
    let first = register(b"First", 1);
    let mut last = first;
    for n in 2..=64 { last = register(b"First",n); }
    let one = register(b"Unlisted", 1);
    let two = register(b"Unlisted", 2);
    assert!(std::ptr::eq(one,two));
    assert_ne!(one.as_ptr(), last.as_ptr());
    assert_eq!(ORIGINS.lock().unwrap().len(),64);
    assert!(std::ptr::eq(register(b"First",1),first));
    // SAFETY: all five are error entries with a uniform signature.
    for f in [first[0],last[0],one[0],one[7],two[7]] { assert_eq!(unsafe { f() },515); }
}
