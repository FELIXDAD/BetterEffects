impl Workspace {
    pub(crate) fn review_start(&mut self, scene: &str) {
        self.first_level = None;
        self.alerts.clear();
        self.dismiss_home();
        match scene {
            "first" => self.offer_performance_level(true),
            "appearance" | "skin" | "motion" => {
                self.show_settings(Some("appearance"));
                self.settings_dialog().review_picker(scene);
            }
            "installed" => {
                self.show_panel(bae_ui_market::PANEL);
                let dock = self.workbench.dock_mut();
                let frame = dock
                    .frame_of(&bae_ui::PanelId::new(bae_ui_market::PANEL))
                    .unwrap();
                dock.toggle_maximize(Some(frame));
            }
            _ => {}
        }
    }
}
