impl View {
    pub(crate) fn review(&mut self, scene: &str) {
        self.removing.clear();
        self.selected.clear();
        self.removed = scene == "removed";
        if self.removed {
            let snapshot = Arc::make_mut(&mut self.snapshot);
            snapshot.removed = snapshot.active.drain(0..2).collect();
        }
        if scene == "remove" {
            self.selected
                .extend(["demo0".to_string(), "demo1".to_string()]);
            self.removing = self.selected.clone();
        }
    }
}
