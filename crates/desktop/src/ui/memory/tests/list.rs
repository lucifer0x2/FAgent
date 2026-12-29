//! The total in the status bar and the list it opens.
use super::*;

#[test]
fn the_total_stands_at_the_right_end_and_grows_to_the_left() {
    let mut window = Window::new();
    let item = window.at("Memory in use: 186 MB");
    // Eight points beyond the amount, which ends 20 before the window.
    assert_eq!(
        (item.right(), item.top(), item.bottom()),
        (1428.0, 868.0, 896.0)
    );
    window.usage = Some(usage(&[("atlas", 1229), ("harbor", 38)]));
    window.settle();
    assert_eq!(window.at("Memory in use: 1.2 GB").right(), item.right());
    window.usage = Some(Usage::default());
    window.settle();
    let small = window.at("Memory in use: 0 MB");
    assert!(small.right() == item.right() && small.left() > item.left());
    // An external server has its projects in its own memory.
    window.usage = None;
    window.settle();
    assert!(!window
        .named
        .iter()
        .any(|(_, name, _)| name.contains("emory")));
}

#[test]
fn the_list_opens_with_the_item_and_closes_with_it_with_escape_and_with_a_click_beside() {
    let mut window = Window::open();
    assert_eq!(window.rows(), ["Atlas, 148 MB, open", "Harbor, 38 MB"]);
    window.click("Memory in use: 186 MB");
    assert!(!window.state.memory.is_open() && window.rows().is_empty());

    window.tabs[0].select(Some("frame".into()));
    window.click("Memory in use: 186 MB");
    window.press(Key::Escape);
    assert!(!window.state.memory.is_open());
    assert_eq!(
        window.tabs[0].selection(),
        Some("frame"),
        "one thing per key"
    );

    window.tabs[0].select(None);
    window.click("Memory in use: 186 MB");
    // The header, which has no control.
    let first = window.at("Atlas, 148 MB, open");
    window.time += 1.0;
    window.click_at(first.min - vec2(0.0, 30.0));
    assert!(
        window.state.memory.is_open(),
        "a click inside is none beside"
    );
    window.time += 1.0;
    window.click_at(BOARD);
    assert!(!window.state.memory.is_open());
    assert_eq!(window.tabs[0].selection(), None, "it only closes the list");
    window.time += 1.0;
    window.click_at(BOARD);
    assert_eq!(window.tabs[0].selection(), Some("frame"));
}

#[test]
fn escape_closes_the_list_before_the_settings_page_below_it() {
    let mut window = Window::new();
    window.show_settings();
    window.click("Memory in use: 186 MB");
    window.press(Key::Escape);
    assert!(window.state.settings.is_some() && !window.state.memory.is_open());
    window.press(Key::Escape);
    assert!(window.state.settings.is_none());
}

#[test]
fn the_list_stands_over_the_bar_at_the_cards_edge_and_grows_upward_to_eight_rows() {
    let mut window = Window::open();
    let ids: Vec<String> = (0..20).map(|index| format!("p{index:02}")).collect();
    let mut tops = Vec::new();
    for count in [1, 4, 8, 9, 20] {
        let rows: Vec<_> = ids[..count].iter().map(|id| (id.as_str(), 9)).collect();
        window.usage = Some(usage(&rows));
        window.settle();
        let first = window.at("p00, 9 MB");
        assert_eq!((first.left(), first.right()), (1071.0, 1413.0));
        assert_eq!(first.height(), 40.0);
        // The header is 55 high, with 8 to the first row and from the last one.
        let last = window.at(&format!("{}, 9 MB", ids[count.min(8) - 1]));
        assert_eq!(last.bottom(), 856.0 - 8.0, "{count} rows");
        tops.push(first.top() - 63.0);
    }
    assert_eq!(tops, [745.0, 613.0, 437.0, 437.0, 437.0]);
    window.usage = Some(Usage::default());
    window.settle();
    let empty = window.at("Nothing is loaded. Open a project to load it.");
    assert_eq!((empty.top(), empty.left()), (741.0 + 75.0, 1062.0 + 17.0));
}

#[test]
fn keys_alone_get_to_every_project_and_scroll_the_list() {
    let ids: Vec<String> = (0..12).map(|index| format!("p{index:02}")).collect();
    let mut window = Window::new();
    window.usage = Some(usage(
        &ids.iter().map(|id| (id.as_str(), 9)).collect::<Vec<_>>(),
    ));
    window.settle();
    window.tab_to("Memory in use: 108 MB");
    window.press(Key::Enter);
    assert!(window.state.memory.is_open());
    for id in &ids {
        let name = format!("Unload {id} from memory");
        assert_eq!(window.focus.as_ref(), Some(&name));
        let button = window.at(&name);
        assert!(
            button.top() >= 437.0 + 55.0 && button.bottom() <= 856.0,
            "{button:?}"
        );
        if id != &ids[11] {
            window.press(Key::Tab);
        }
    }
    window.press(Key::Space);
    assert_eq!(window.unloaded(), ["p11"]);
}

#[test]
fn a_project_without_a_tab_is_unloaded_at_once() {
    let mut window = Window::open();
    window.click("Unload Harbor from memory");
    assert_eq!(window.unloaded(), ["harbor"]);
    assert!(window.state.memory.is_open() && !window.state.memory.is_asking());
}

#[test]
fn the_second_press_of_a_double_click_unloads_no_other_project() {
    let mut window = Window::open();
    window.tabs.clear();
    window.active = None;
    window.settle();
    let at = window.at("Unload Harbor from memory").center();
    window.click_at(at);
    assert_eq!(window.unloaded(), ["harbor"]);
    // Atlas has moved down to where Harbor was.
    window.usage = Some(usage(&[("atlas", 148)]));
    window.click_at(at);
    assert_eq!(window.at("Unload Atlas from memory").center(), at);
    assert!(window.unloaded().is_empty());
    window.time += 1.0;
    window.click_at(at);
    assert_eq!(window.unloaded(), ["atlas"]);
}

#[test]
fn a_project_is_called_by_its_tab_then_by_the_list_then_by_its_id() {
    let mut window = Window::open();
    window.usage = Some(usage(&[("atlas", 148), ("harbor", 38), ("p_new", 2)]));
    window.projects = Ok(vec![
        listed("atlas", "Old name"),
        listed("harbor", "Harbor"),
    ]);
    window.settle();
    let rows = ["Atlas, 148 MB, open", "Harbor, 38 MB", "p_new, 2 MB"];
    assert_eq!(window.rows(), rows);
    window.projects = Err(SourceError::new("STORAGE_BUSY", "busy"));
    window.tabs = vec![Tab::new("atlas".into(), String::new())];
    // A board that loads never rests.
    window.pass(Vec::new());
    assert_eq!(window.rows()[..2], ["atlas, 148 MB, open", "harbor, 38 MB"]);
}

#[test]
fn everything_fits_the_smallest_window() {
    let mut window = Window::new();
    window.size = vec2(980.0, 600.0);
    let long = "An internationalization project with a name that fits nowhere at all";
    window.tabs.clear();
    for _ in 0..5 {
        let page = node("page", None, "page", json!({"name":long}));
        let mut tab = fixture::named("atlas", long, json!([page]));
        fixture::load(&mut tab);
        window.tabs.push(tab);
    }
    let ids: Vec<String> = (0..9).map(|index| format!("p{index}")).collect();
    let mut rows = vec![("atlas", 1023)];
    rows.extend(ids.iter().map(|id| (id.as_str(), 1000)));
    window.usage = Some(usage(&rows));
    window.settle();
    window.click("Memory in use: 9.8 GB");
    let inside = Rect::from_min_size(Pos2::ZERO, window.size);
    let below_the_tabs = inside.with_min_y(58.0);
    let row = window.at(&format!("{long}, 1023 MB, 5 tabs"));
    assert!(below_the_tabs.contains_rect(row.expand2(vec2(9.0, 63.0))));
    window.click(&format!("Unload {long} from memory"));
    for name in ["Cancel", "Close 5 tabs and unload"] {
        assert!(inside.contains_rect(window.at(name).expand(24.0)), "{name}");
    }
}

#[test]
fn a_window_that_was_told_to_close_the_list_does() {
    let mut window = Window::asking();
    window.state.memory.close();
    window.settle();
    assert!(!window.state.memory.is_open() && !window.state.memory.is_asking());
    window.click("Memory in use: 186 MB");
    assert!(window.state.memory.is_open());
}

#[test]
fn a_key_that_is_held_opens_the_list_and_unloads_nothing() {
    for key in [Key::Enter, Key::Space] {
        let mut window = Window::new();
        window.usage = Some(usage(&[("harbor", 38)]));
        window.settle();
        window.tab_to("Memory in use: 38 MB");
        window.hold(key);
        assert!(window.state.memory.is_open());
        assert!(window.unloaded().is_empty(), "{key:?}");
        window.hold(key);
        assert_eq!(window.unloaded(), ["harbor"], "{key:?}: once");
    }
}

#[test]
fn a_key_that_is_held_does_not_open_and_close_an_empty_list_in_turn() {
    for key in [Key::Enter, Key::Space] {
        let mut window = Window::new();
        window.usage = Some(Usage::default());
        window.settle();
        window.tab_to("Memory in use: 0 MB");
        window.hold(key);
        assert!(window.state.memory.is_open(), "{key:?}");
        window.hold(key);
        assert!(!window.state.memory.is_open(), "{key:?}");
    }
}

#[test]
fn a_closed_list_costs_no_second_pass() {
    let mut window = Window::open();
    window.click("Memory in use: 186 MB");
    window.usage = Some(usage(&[("atlas", 148)]));
    window.settle();
    let before = window.context.cumulative_pass_nr();
    for _ in 0..10 {
        window.pass(Vec::new());
    }
    assert_eq!(window.context.cumulative_pass_nr() - before, 10);
}

#[test]
fn a_click_on_the_library_beside_the_list_only_closes_it() {
    let mut window = Window::open();
    window.active = None;
    window.settle();
    let cards = window.named.iter();
    let mut cards = cards
        .filter(|(role, name, _)| *role == accesskit::Role::Button && name.starts_with("Harbor, "));
    let card = cards.next().unwrap().2.center();
    window.time += 1.0;
    window.click_at(card);
    assert!(!window.state.memory.is_open() && window.actions.is_empty());
    window.time += 1.0;
    window.click_at(card);
    assert!(
        matches!(&window.actions[..], [Action::Open(project)] if project.project_id == "harbor")
    );
}
