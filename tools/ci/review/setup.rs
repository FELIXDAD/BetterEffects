impl Form {
    pub(crate) fn sample() -> Self {
        let mut f = Self::new(Setup {
            project: "Orbit".into(),
            read_only: false,
            scan: Arc::new(|_, _| None),
            install: Box::new(|_| {}),
            status: Box::new(|_| Installation::Available("Line Art".into())),
        });
        f.report = Some(Report {
            team: Some("Studio".into()),
            version: Some(bae_platform::VERSION.into()),
            plugins: vec![Missing {
                name: "Line Art".into(),
            }],
            fonts: vec![Missing {
                name: "Orbit Sans".into(),
            }],
            footage: vec!["Coast.mov".into(), "Light.png".into()],
            bytes: 480 << 20,
            bytes_per_second: 6 << 20,
            ..Default::default()
        });
        f
    }
}
