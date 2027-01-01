impl List {
    pub(crate) fn review_remove(&mut self) {
        self.selected = Some(self.rows[0].id);
    }
}
