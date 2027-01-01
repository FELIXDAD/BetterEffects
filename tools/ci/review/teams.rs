impl List {
    pub(crate) fn review(rows: Vec<Team>) -> Self {
        Self {
            loaded: true,
            rows,
            latency: vec![Some(Some(7)), Some(Some(38)), Some(None)],
            ..Default::default()
        }
    }
}
