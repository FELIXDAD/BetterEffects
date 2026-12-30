    #[test]
    fn repeated_render_errors_are_announced_once_per_plugin() {
        let notices = Notices::default();
        let failed = |plugin: &str, detail: &str| Notice {
            kind: NoticeKind::RenderFailed,
            plugin: plugin.into(),
            detail: detail.into(),
        };
        let first = failed("A", "512");
        notices.post(first.clone());
        notices.post(first.clone());
        assert_eq!(notices.take(), std::slice::from_ref(&first));
        notices.clone().post(first);
        let different = [failed("B", "512"), failed("A", "513")];
        for notice in &different {
            notices.post(notice.clone());
        }
        assert_eq!(notices.take(), different);
        let message = Notice { kind: NoticeKind::Says, ..failed("A", "512") };
        notices.post(message.clone());
        notices.post(message.clone());
        assert_eq!(notices.take(), [message.clone(), message]);
    }

