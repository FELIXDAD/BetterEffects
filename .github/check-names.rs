    #[test]
    fn chinese_categories_on_utf8_windows() {
        let name = padded("测试名称");
        let category = b"\x08\xd6\xd0\xce\xc4\xb7\xd6\xc0\xe0\0\0\0";
        let matched = padded("Test Names");
        let pipl = windows(
            5,
            &[
                (b"kind", b"TKFe", 4),
                (b"name", &name, name.len()),
                (b"catg", category, category.len()),
                (b"8664", b"Main\0\0\0\0", 8),
                (b"eMNA", &matched, matched.len()),
            ],
        );
        let info = read_pipl(&pipl, Order::Little).unwrap();
        assert_eq!(info.name, "测试名称");
        assert_eq!(info.match_name.as_str(), "Test Names");
        assert_eq!(info.category, "中文分类");
        assert_eq!(cut_text(category).as_deref(), Some("中文分类"));
    }
