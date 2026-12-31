pub(crate) static LAG_COPY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
impl PlaybackPreview {
    pub(crate) fn test_epoch(&self) -> u64 {
        self.shared.state.lock().unwrap().epoch
    }
    pub(crate) fn in_front(&self) {
        *self.shared.test_behind.lock().unwrap() = None;
    }
}
