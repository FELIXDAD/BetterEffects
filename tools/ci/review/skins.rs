impl SettingsDialog {
    pub fn review_picker(&mut self, scene: &str) {
        self.skin_hover.open = matches!(scene, "skin" | "motion");
        self.skin_hover.motion = scene == "motion";
    }
}
