from pathlib import Path
w=Path(__file__).resolve().parent
def add(file,src,marker):
    p=Path(file)
    s=p.read_text()
    assert s.count(marker)==1
    t=(w/src).read_text()
    assert t not in s
    p.write_text(s.replace(marker,t+marker))
add('crates/bae-aex-runner/src/host.rs','host-test.rs','    /// A simulation reads the layer of a layer parameter at every step up to')
add('crates/bae-plugin/src/native/mod.rs','notice-test.rs','    #[test]\n    fn a_full_checkout_can_serve_the_same_frame_but_not_a_crop_or_new_time()')
