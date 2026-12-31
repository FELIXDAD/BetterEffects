
#[test]
fn tracing_preserves_the_eighth_extension_across_versions() {
    // Request longest and newest versions first. Inspect only positions proven
    // valid by the original allocation, then compare the traced copy.
    let mut copied = 0;
    for &(name, versions) in crate::ae_suites::SUITES.iter().rev() {
        for &version in versions.iter().rev() {
            let Some(info) = crate::suite_table::SUITES.iter()
                .find(|s| s.name == name && s.version == version) else { continue };
            let real = crate::host::given(name, version).unwrap();
            let (_, total, tail) = TAILS.lock().unwrap().iter()
                .find(|t| t.0 == real as usize).copied().unwrap();
            let last = info.fns.len() + 7;
            assert!(last < total && last >= total - tail, "{} v{version}: slot {last} outside extension range {}..{total}", String::from_utf8_lossy(name), total-tail);
            let traced = crate::spy::suite(name, version, real);
            if crate::spy::on() { assert_ne!(traced,real); }
            // SAFETY: the extension above is present in both tables.
            unsafe {
                let f = *real.cast::<Tail>().add(last);
                let copy = *traced.cast::<Tail>().add(last);
                assert!(std::ptr::fn_addr_eq(f,copy));
                if tail == EXTRA && total != crate::aegp::STUB_SLOTS {
                    assert_eq!(copy(),515);
                    copied += 1;
                }
            }
        }
    }
    assert!(copied > 20);
    println!("confirmed {copied} copied tail calls");
}
