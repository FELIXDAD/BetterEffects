fn review_service() -> &'static Arc<Service> {
    use bae_platform::discovered::{CEP, Discoveries, NATIVE, PANEL, Product, SCRIPT};
    static LOCAL: std::sync::OnceLock<Arc<Service>> = std::sync::OnceLock::new();
    LOCAL.get_or_init(|| {
        let dirs = bae_platform::AppDirs::resolve().unwrap();
        let service = Service::start(&dirs, bae_market::Source::bae(), None, |_| {});
        let list = Discoveries::default();
        let mut rows = Vec::new();
        for (i, (kind, title, vendor, version, update)) in [
            (NATIVE, "Line Art", "Moonrise", "1.2.0", "1.3.0"),
            (NATIVE, "Paper Texture", "Studio North", "2.1.0", "2.1.2"),
            (PANEL, "Palette", "Moonrise", "1.0.0", ""),
            (SCRIPT, "Fit to Frame", "Studio North", "1.0.0", ""),
            (CEP, "Frame Tools", "Studio North", "1.4.0", ""),
        ]
        .into_iter()
        .enumerate()
        {
            let ext = match kind {
                NATIVE => "aex",
                CEP => "xml",
                _ => "jsx",
            };
            rows.push(Product {
                id: format!("demo{i}"),
                kind,
                name: title.into(),
                vendor: vendor.into(),
                files: vec![
                    format!(
                        "Example/{}/{title}.{ext}",
                        match kind {
                            NATIVE => "Plug-ins",
                            CEP => "Extensions",
                            _ => "Scripts",
                        }
                    )
                    .into(),
                ],
                version: version.into(),
                update: update.into(),
                effects: if kind == NATIVE {
                    vec![
                        (format!("demo{i}"), title.into()),
                        (format!("demo{i}Edge"), format!("{title} Edge")),
                    ]
                } else {
                    Vec::new()
                },
                ..Default::default()
            });
        }
        list.publish(&[NATIVE, SCRIPT, CEP, PANEL], rows);
        service.connect_ae(crate::Sources {
            list,
            turn: Default::default(),
            reason: str::to_owned,
            change: Box::new(|_| false),
        });
        service
    })
}
