use bae_i18n::{Lang, all_pairs, packed, register, register_base, set_lang, tr};

#[test]
fn packed_tables_preserve_order_fallback_and_last_registration() {
    const WORDS: &[(&str, &str)] = &[
        ("First", "一"),
        ("Close", "关闭"),
        ("Blank", ""),
        ("Mixed", "🔍 搜索 {name}…\nCtrl+F"),
        ("Close", "收起"),
    ];
    let table = packed!(WORDS);
    assert!(table.iter().eq(WORDS.iter().copied()));
    assert_eq!(packed!(&[]).iter().len(), 0);
    register(&[("First", "之前")]);
    register_base(table.iter());
    set_lang(Lang::Zh);
    assert_eq!(tr("First"), "之前");
    assert_eq!(tr("Close"), "关闭");
    table.register();
    assert_eq!(tr("Close"), "收起");
    let registered = all_pairs();
    assert_eq!(registered.len(), 4);
    register(&[("Close", "后来")]);
    for lang in [Lang::En, Lang::Zh] {
        set_lang(lang);
        for (en, zh) in &registered {
            let expected = match lang {
                Lang::En => *en,
                Lang::Zh if *en == "Close" => "后来",
                Lang::Zh => *zh,
            };
            assert_eq!(tr(en), expected);
        }
        assert_eq!(tr("Unknown"), "Unknown");
    }
}
