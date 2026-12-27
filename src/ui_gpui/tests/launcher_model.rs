#[path = "../src/launcher_model.rs"]
mod launcher_model;

use launcher_model::{
    next_quick_sort, normalize_history_items, parse_activation_result, parse_history_response,
    quick_switch_index, should_hide_after_activation, HistoryCycleState, HistoryDirection,
    LauncherActivationResult, LauncherActivationStatus, LauncherCategory, LauncherEmptyHint,
    LauncherHistoryItem, LauncherHistoryResponse, LauncherListState, LauncherQueryRequest,
    LauncherQueryResult, LauncherQueryState, LauncherRow, LauncherSort, LauncherSortDir,
    SEARCH_HISTORY_MAX_ITEMS,
};
use serde_json::json;

fn rows(count: usize) -> Vec<LauncherRow> {
    (0..count)
        .map(|index| LauncherRow {
            id: format!("row-{index}"),
            title: format!("Row {index}"),
            ..LauncherRow::default()
        })
        .collect()
}

#[test]
fn more_than_eight_rows_scroll_to_last_item() {
    let mut list = LauncherListState::new();
    list.set_rows(rows(12));

    assert_eq!(list.rows().len(), 12);
    assert_eq!(list.selected(), Some(0));
    assert_eq!(list.visible_rows(), 8);
    assert_eq!(
        list.selected_row().map(|row| row.id.as_str()),
        Some("row-0")
    );
    assert_eq!(list.visible_slice().len(), 8);
    assert_eq!(list.scroll_offset(), 0);

    for _ in 0..11 {
        list.move_down();
    }
    assert_eq!(list.selected(), Some(11));
    assert_eq!(list.scroll_offset(), 4);
    assert_eq!(list.visible_slice()[7].id, "row-11");

    list.move_down();
    assert_eq!(list.selected(), Some(11));

    for _ in 0..11 {
        list.move_up();
    }
    assert_eq!(list.selected(), Some(0));
    assert_eq!(list.scroll_offset(), 0);
}

#[test]
fn page_home_and_end_keep_selection_visible() {
    let mut list = LauncherListState::new();
    list.set_rows(rows(20));

    list.page_down();
    assert_eq!(list.selected(), Some(8));
    assert_eq!(list.scroll_offset(), 8);
    list.page_down();
    assert_eq!(list.selected(), Some(16));
    assert_eq!(list.scroll_offset(), 12);
    list.page_down();
    assert_eq!(list.selected(), Some(19));
    assert_eq!(list.scroll_offset(), 12);

    list.page_up();
    assert_eq!(list.selected(), Some(11));
    assert_eq!(list.scroll_offset(), 4);

    list.end();
    assert_eq!(list.selected(), Some(19));
    assert_eq!(list.scroll_offset(), 12);
    assert!(list.visible_slice().iter().any(|row| row.id == "row-19"));

    list.home();
    assert_eq!(list.selected(), Some(0));
    assert_eq!(list.scroll_offset(), 0);
}

#[test]
fn visible_slice_is_bounded_by_viewport_and_result_length() {
    let mut list = LauncherListState::new();
    assert_eq!(list.visible_slice(), &[]);

    list.set_rows(rows(3));
    assert_eq!(list.visible_slice().len(), 3);
    list.end();
    assert_eq!(list.visible_slice().len(), 3);

    list.set_rows(rows(10));
    list.end();
    let visible = list.visible_slice();
    assert_eq!(visible.len(), 8);
    assert_eq!(visible.first().map(|row| row.id.as_str()), Some("row-2"));
    assert_eq!(visible.last().map(|row| row.id.as_str()), Some("row-9"));

    list.set_visible_rows(4);
    assert_eq!(list.visible_slice().len(), 4);
    assert_eq!(list.scroll_offset(), 6);
}

#[test]
fn query_changes_reset_selection_without_losing_complete_result() {
    let mut state = LauncherQueryState::new();
    state.apply_result(LauncherQueryResult {
        rows: rows(10),
        category: "app".into(),
        everything_available: true,
        routes_to_everything: false,
    });
    state.list_mut().end();
    assert_eq!(state.list().selected(), Some(9));

    state.set_query("next");
    assert_eq!(state.query(), "next");
    assert_eq!(state.category(), LauncherCategory::App);
    assert_eq!(state.list().selected(), Some(0));
    assert_eq!(state.list().scroll_offset(), 0);
    assert_eq!(state.result().map(|result| result.rows.len()), Some(10));
    assert_eq!(state.list().rows().len(), 10);
    assert_eq!(
        state.query_request(),
        LauncherQueryRequest::Host {
            query: "next",
            category: LauncherCategory::App,
        }
    );

    state.set_query("  file:readme  ");
    assert_eq!(
        state.everything_request(),
        LauncherQueryRequest::Everything {
            query: "  file:readme  ",
        }
    );
}

#[test]
fn categories_cover_the_host_query_contract() {
    assert_eq!(LauncherCategory::ALL.len(), 4);
    for category in LauncherCategory::ALL {
        assert_eq!(LauncherCategory::parse(category.as_str()), Some(category));
    }
    assert_eq!(LauncherCategory::parse("unknown"), None);
}

#[test]
fn empty_hints_follow_host_everything_route_and_category() {
    let mut state = LauncherQueryState::with_category(LauncherCategory::File);
    state.apply_result(LauncherQueryResult::default());
    assert_eq!(state.empty_hint(), Some(LauncherEmptyHint::TypeFileOrPath));

    state.apply_result(LauncherQueryResult {
        rows: Vec::new(),
        category: "file".into(),
        everything_available: true,
        routes_to_everything: true,
    });
    assert_eq!(
        state.empty_hint(),
        Some(LauncherEmptyHint::SearchEverything)
    );

    state.apply_result(LauncherQueryResult {
        routes_to_everything: true,
        ..LauncherQueryResult::default()
    });
    assert_eq!(
        state.empty_hint(),
        Some(LauncherEmptyHint::EverythingUnavailable)
    );

    state.set_category(LauncherCategory::App);
    state.set_query("missing");
    state.apply_result(LauncherQueryResult::default());
    assert_eq!(state.empty_hint(), Some(LauncherEmptyHint::NoMatches));
}

#[test]
fn activation_visibility_matches_native_host_policy() {
    let failed_everything = LauncherActivationResult {
        status: LauncherActivationStatus::Failed,
        action: "everything".into(),
        should_hide: true,
        message: "not found".into(),
    };
    assert!(!should_hide_after_activation(&failed_everything));

    let failed_legacy = LauncherActivationResult {
        action: "legacy".into(),
        ..failed_everything.clone()
    };
    assert!(!should_hide_after_activation(&failed_legacy));

    let activated_everything = LauncherActivationResult {
        status: LauncherActivationStatus::Activated,
        ..failed_everything
    };
    assert!(should_hide_after_activation(&activated_everything));

    assert!(!should_hide_after_activation(&LauncherActivationResult {
        status: LauncherActivationStatus::NoOp,
        should_hide: true,
        ..LauncherActivationResult::default()
    }));
    assert!(!should_hide_after_activation(&LauncherActivationResult {
        status: LauncherActivationStatus::NotFound,
        should_hide: true,
        ..LauncherActivationResult::default()
    }));

    assert!(should_hide_after_activation(&LauncherActivationResult {
        status: LauncherActivationStatus::HostRequired,
        action: "paste".into(),
        should_hide: true,
        ..LauncherActivationResult::default()
    }));
}

#[test]
fn parses_host_activation_json() {
    let result = parse_activation_result(
        &json!({
            "status": "failed",
            "action": "everything",
            "shouldHide": true,
            "message": "Everything could not be opened"
        })
        .to_string(),
    )
    .unwrap();

    assert_eq!(result.status, LauncherActivationStatus::Failed);
    assert_eq!(result.action, "everything");
    assert!(result.should_hide);
    assert_eq!(result.message, "Everything could not be opened");
    assert!(!should_hide_after_activation(&result));
    assert!(parse_activation_result("not json").is_err());

    let pascal_case = parse_activation_result(
        &json!({
            "status": "NoOp",
            "action": "everything",
            "shouldHide": true,
            "message": ""
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(pascal_case.status, LauncherActivationStatus::NoOp);
    assert!(!should_hide_after_activation(&pascal_case));
}

#[test]
fn dto_uses_camel_case_and_defaults() {
    let row: LauncherRow = serde_json::from_value(json!({
        "id": "app-1",
        "title": "Editor",
        "iconPath": "editor.ico",
        "clipId": 42,
        "actionData": { "query": "editor" }
    }))
    .unwrap();

    assert_eq!(row.id, "app-1");
    assert_eq!(row.icon_path, "editor.ico");
    assert_eq!(row.clip_id, 42);
    assert_eq!(row.action_data, json!({ "query": "editor" }));
    assert_eq!(row.subtitle, "");
    assert_eq!(row.action, "");
    assert_eq!(
        serde_json::to_value(&row).unwrap()["iconPath"],
        "editor.ico"
    );

    let result: LauncherQueryResult = serde_json::from_value(json!({
        "rows": [row],
        "everythingAvailable": true,
        "routesToEverything": true
    }))
    .unwrap();
    assert_eq!(result.rows.len(), 1);
    assert_eq!(result.category, "");
    assert!(result.everything_available);
    assert!(result.routes_to_everything);
    assert_eq!(
        serde_json::to_value(&result).unwrap()["routesToEverything"],
        true
    );

    let default_row = LauncherRow::default();
    assert_eq!(default_row.action_data, serde_json::Value::Null);
    assert_eq!(
        LauncherActivationResult::default().status,
        LauncherActivationStatus::NoOp
    );
}

#[test]
fn history_response_parses_normal_failed_empty_and_partial_entries() {
    let parsed = parse_history_response(&json!({
        "success": true,
        "history": [
            { "search": "  readme  ", "searchCount": 4, "lastSearchDate": 1700000000u64 },
            { "search": "report" },
            { "search": "README", "searchCount": 2 },
            { "search": "   " },
            { "searchCount": 3 },
            { "query": "legacy" },
            { "search": 42 },
            "plain",
            null
        ]
    }));
    assert!(parsed.success);
    assert_eq!(
        parsed.history,
        vec![
            LauncherHistoryItem {
                search: "readme".into(),
                search_count: Some(4),
                last_search_date: Some(1_700_000_000),
            },
            LauncherHistoryItem {
                search: "report".into(),
                ..Default::default()
            },
            LauncherHistoryItem {
                search: "legacy".into(),
                ..Default::default()
            },
            LauncherHistoryItem {
                search: "plain".into(),
                ..Default::default()
            },
        ]
    );

    let failed = parse_history_response(&json!({
        "success": false,
        "history": [{ "search": "x" }]
    }));
    assert!(!failed.success);
    assert!(failed.history.is_empty());

    let empty = parse_history_response(&json!({ "success": true, "history": [] }));
    assert!(empty.success);
    assert!(empty.history.is_empty());

    let missing = parse_history_response(&json!({ "success": true }));
    assert!(missing.success);
    assert!(missing.history.is_empty());

    assert_eq!(
        parse_history_response(&json!(null)),
        LauncherHistoryResponse::default()
    );
    assert_eq!(
        parse_history_response(&json!([])),
        LauncherHistoryResponse::default()
    );
    assert!(!parse_history_response(&json!({ "history": [{ "search": "x" }] })).success);
}

#[test]
fn history_normalization_drops_empty_terms_dedups_and_caps_page_size() {
    let items = (0..40).map(|index| LauncherHistoryItem {
        search: format!("term-{index}"),
        ..Default::default()
    });
    assert_eq!(
        normalize_history_items(items).len(),
        SEARCH_HISTORY_MAX_ITEMS
    );

    let normalized = normalize_history_items(vec![
        LauncherHistoryItem {
            search: "  Rust ".into(),
            search_count: Some(0),
            ..Default::default()
        },
        LauncherHistoryItem {
            search: "rust".into(),
            ..Default::default()
        },
        LauncherHistoryItem {
            search: String::new(),
            ..Default::default()
        },
        LauncherHistoryItem {
            search: "   ".into(),
            ..Default::default()
        },
        LauncherHistoryItem {
            search: "GPUI".into(),
            ..Default::default()
        },
    ]);
    assert_eq!(normalized.len(), 2);
    assert_eq!(normalized[0].search, "Rust");
    assert_eq!(normalized[0].search_count, None);
    assert_eq!(normalized[1].search, "GPUI");
}

#[test]
fn history_cycle_walks_older_newer_and_restores_original_input() {
    let history: Vec<LauncherHistoryItem> = ["newest", "middle", "oldest"]
        .into_iter()
        .map(|search| LauncherHistoryItem {
            search: search.into(),
            ..Default::default()
        })
        .collect();
    let mut state = HistoryCycleState::new();
    assert_eq!(state.step(HistoryDirection::Newer, "draft", &history), None);
    assert!(!state.is_browsing());

    assert_eq!(
        state
            .step(HistoryDirection::Older, "draft", &history)
            .as_deref(),
        Some("newest")
    );
    assert!(state.is_browsing());
    assert_eq!(
        state
            .step(HistoryDirection::Older, "newest", &history)
            .as_deref(),
        Some("middle")
    );
    assert_eq!(
        state
            .step(HistoryDirection::Older, "middle", &history)
            .as_deref(),
        Some("oldest")
    );
    assert_eq!(
        state
            .step(HistoryDirection::Older, "oldest", &history)
            .as_deref(),
        Some("oldest")
    );
    assert_eq!(
        state
            .step(HistoryDirection::Newer, "oldest", &history)
            .as_deref(),
        Some("middle")
    );
    assert_eq!(
        state
            .step(HistoryDirection::Newer, "middle", &history)
            .as_deref(),
        Some("newest")
    );
    assert_eq!(
        state
            .step(HistoryDirection::Newer, "newest", &history)
            .as_deref(),
        Some("draft")
    );
    assert!(!state.is_browsing());
    assert_eq!(state.step(HistoryDirection::Newer, "draft", &history), None);

    let mut empty_state = HistoryCycleState::new();
    assert_eq!(
        empty_state.step(HistoryDirection::Older, "draft", &[]),
        None
    );
    assert!(!empty_state.is_browsing());
    assert_eq!(
        empty_state.step(HistoryDirection::Newer, "draft", &[]),
        None
    );

    let mut shrinking = HistoryCycleState::new();
    shrinking.step(HistoryDirection::Older, "draft", &history);
    shrinking.step(HistoryDirection::Older, "newest", &history);
    shrinking.clamp(1);
    assert_eq!(
        shrinking
            .step(HistoryDirection::Newer, "middle", &history[..1])
            .as_deref(),
        Some("draft")
    );
    shrinking.step(HistoryDirection::Older, "draft", &history);
    shrinking.clamp(0);
    assert!(!shrinking.is_browsing());
}

#[test]
fn quick_sort_cycle_and_ctrl_digit_indexes() {
    assert_eq!(
        next_quick_sort(LauncherSort::Relevance, LauncherSortDir::Desc),
        (LauncherSort::Date, LauncherSortDir::Desc)
    );
    assert_eq!(
        next_quick_sort(LauncherSort::Date, LauncherSortDir::Desc),
        (LauncherSort::Date, LauncherSortDir::Asc)
    );
    assert_eq!(
        next_quick_sort(LauncherSort::Date, LauncherSortDir::Asc),
        (LauncherSort::Relevance, LauncherSortDir::Desc)
    );
    assert_eq!(
        next_quick_sort(LauncherSort::Name, LauncherSortDir::Asc),
        (LauncherSort::Relevance, LauncherSortDir::Desc)
    );
    assert_eq!(quick_switch_index(0, 1), Some(0));
    assert_eq!(quick_switch_index(4, 9), Some(12));
    assert_eq!(quick_switch_index(0, 0), None);
    assert_eq!(quick_switch_index(0, 10), None);
}
