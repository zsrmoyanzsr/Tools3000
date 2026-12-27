#[path = "../src/clipboard_model.rs"]
mod clipboard_model;

#[cfg(test)]
mod clipboard_pinyin_integration {
    use super::clipboard_model::{ClipboardItem, ClipboardKind, ClipboardListState};

    #[test]
    fn clipboard_search_matches_pinyin_from_external_test_target() {
        let mut report = ClipboardItem {
            id: 1,
            kind: ClipboardKind::Text,
            preview: "年度报告".into(),
            text: Some("年度报告全文".into()),
            ..Default::default()
        };
        report.source_app = "Notepad".into();
        let wechat = ClipboardItem {
            id: 2,
            kind: ClipboardKind::Text,
            preview: "hello".into(),
            source_app: "微信".into(),
            text: Some("微信消息".into()),
            ..Default::default()
        };

        let mut state = ClipboardListState::new();
        state.set_items(vec![report, wechat]);
        let ids = |state: &ClipboardListState| -> Vec<u64> {
            state.visible_items().iter().map(|item| item.id).collect()
        };

        state.set_search("ndbg");
        assert_eq!(ids(&state), vec![1]);
        state.set_search("niandubaogao");
        assert_eq!(ids(&state), vec![1]);
        state.set_search("wx");
        assert_eq!(ids(&state), vec![2]);
        state.set_search("weixin");
        assert_eq!(ids(&state), vec![2]);
        state.set_search("no-match");
        assert!(ids(&state).is_empty());
    }
}
