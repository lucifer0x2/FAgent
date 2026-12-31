//! The question before an unload that closes tabs.
use super::*;

#[test]
fn a_project_with_a_tab_is_asked_about_first() {
    let mut window = Window::asking();
    assert!(window.unloaded().is_empty());
    assert!(window.shows(
        "This closes its tab and frees 148 MB. Nothing is lost: every change is saved, and \
         opening the project loads it back."
    ));
    assert!(
        window.rows().contains(&"Atlas Cover"),
        "{:?}",
        window.rows()
    );
    assert_eq!(window.focus.as_deref(), Some("Cancel"));
    let (cancel, unload) = (window.at("Cancel"), window.at("Close tab and unload"));
    assert_eq!(
        cancel,
        Rect::from_min_size(pos2(630.0, 525.0), vec2(94.0, 40.0))
    );
    assert_eq!(
        unload,
        Rect::from_min_size(pos2(734.0, 525.0), vec2(182.0, 40.0))
    );
    window.click("Close tab and unload");
    assert_eq!(window.unloaded(), ["atlas"]);
    assert!(!window.state.memory.is_asking());
    assert!(window.state.memory.is_open(), "it shows the new total");
}

type Way = fn(&mut Window);

#[test]
fn a_question_can_be_cancelled_in_every_way_and_the_list_stays() {
    let ways: [(&str, Way); 4] = [
        ("the button", |window| window.click("Cancel")),
        ("Escape", |window| window.press(Key::Escape)),
        ("Enter, on the button in focus", |window| {
            window.press(Key::Enter)
        }),
        ("a click on the dimmed window", |window| {
            window.time += 1.0;
            window.click_at(pos2(300.0, 300.0));
        }),
    ];
    for (way, cancel) in ways {
        let mut window = Window::asking();
        cancel(&mut window);
        assert!(
            !window.state.memory.is_asking() && !window.areas.iter().any(|name| name == QUESTION),
            "{way}"
        );
        assert!(window.state.memory.is_open(), "{way}");
        assert!(window.unloaded().is_empty(), "{way}");
    }
}

#[test]
fn a_click_on_the_question_itself_is_no_answer() {
    let mut window = Window::asking();
    let beside_the_buttons = window.at("Cancel").left_center() - vec2(60.0, 0.0);
    window.time += 1.0;
    window.click_at(beside_the_buttons);
    assert!(window.state.memory.is_asking());
    // Nor is the second press of the double click that raised it.
    let mut window = Window::open();
    let at = window.at("Unload Atlas from memory").center();
    window.click_at(at);
    window.click_at(at);
    assert!(window.state.memory.is_asking());
    window.time += 1.0;
    window.click_at(at);
    assert!(!window.state.memory.is_asking());
}

#[test]
fn the_question_is_answered_with_keys_and_the_focus_returns() {
    let mut window = Window::open();
    window.tab_to("Unload Atlas from memory");
    window.press(Key::Enter);
    assert_eq!(window.focus.as_deref(), Some("Cancel"));
    window.press(Key::Tab);
    assert_eq!(window.focus.as_deref(), Some("Close tab and unload"));
    window.press(Key::Tab);
    window.press(Key::Tab);
    let within = ["Cancel", "Close tab and unload"];
    assert!(window
        .focus
        .as_deref()
        .is_none_or(|name| within.contains(&name)));
    window.press(Key::Escape);
    assert_eq!(window.focus.as_deref(), Some("Unload Atlas from memory"));
    window.press(Key::Enter);
    window.press(Key::Tab);
    window.press(Key::Enter);
    assert_eq!(window.unloaded(), ["atlas"]);
}

/// Everything below the question that a key or a click could change.
fn below(window: &Window) -> impl PartialEq + std::fmt::Debug {
    let tab = window.tabs.first();
    (
        tab.map(|tab| {
            (
                tab.camera,
                tab.selection().map(str::to_owned),
                tab.is_moving(),
            )
        }),
        window.active,
        (window.state.tool == Tool::Hand, window.state.search.clone()),
        (
            window.state.memory.is_open(),
            window.state.memory.is_asking(),
        ),
        window.state.settings.is_some(),
    )
}

#[test]
fn no_key_and_no_click_passes_the_question() {
    for library in [false, true] {
        let mut window = Window::asking();
        window.tabs[0].select(Some("frame".into()));
        if library {
            window.active = None;
        }
        window.settle();
        let before = below(&window);
        for key in [Key::Num0, Key::Num1, Key::Plus, Key::Minus, Key::H, Key::V] {
            window.press(key);
            window.press_with(Modifiers::COMMAND, key);
        }
        for key in [Key::ArrowDown, Key::ArrowUp, Key::Slash] {
            window.press(key);
        }
        window.pass(vec![Event::Text("/".into()), Event::Text("a".into())]);
        window.pass(vec![Event::Copy]);
        window.pass(vec![Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        for at in [BOARD, pos2(700.0, 20.0), pos2(150.0, 105.0)] {
            // A scroll, over the question and beside it.
            window.pass(vec![
                Event::PointerMoved(at),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -80.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Trackpad,
                    modifiers: Modifiers::NONE,
                },
            ]);
            window.settle();
        }
        assert_eq!(below(&window), before);
        assert!(window.actions.is_empty());

        // A click beside it cancels, and does nothing else.
        let mut names = vec!["Settings", "Projects", "Close Atlas", "Local: settings"];
        names.push(if library { "Atlas" } else { "Zoom to fit" });
        for name in names {
            window.state.memory.ask("atlas");
            window.settle();
            window.click(name);
            assert!(window.actions.is_empty(), "{name}");
            assert!(!window.state.memory.is_asking(), "{name}");
            window.state.memory.ask("atlas");
            window.settle();
            assert_eq!(below(&window), before, "{name}");
        }
    }
}

#[test]
fn several_tabs_are_counted_and_listed_with_their_pages() {
    let mut window = Window::open();
    for _ in 0..5 {
        window.tabs.push(atlas("guides"));
    }
    window.settle();
    assert_eq!(window.rows()[0], "Atlas, 148 MB, 6 tabs");
    window.click("Unload Atlas from memory");
    let text = "This closes its 6 tabs and frees 148 MB.";
    assert!(window
        .named
        .iter()
        .any(|(_, name, _)| name.starts_with(text)));
    let pages = |window: &Window, name: &str| {
        let rows = window.rows();
        rows.iter().filter(|row| **row == name).count()
    };
    assert_eq!(pages(&window, "Atlas Cover"), 1);
    assert_eq!(pages(&window, "Atlas City guides"), 5);
    assert!(window.shows("Close 6 tabs and unload"));

    // The card is 414 high from five tabs on, and 40 lower for each tab less from four on.
    let mut lists = Vec::new();
    while !window.tabs.is_empty() {
        window.settle();
        if window.state.memory.is_asking() {
            let cancel = window.at("Cancel");
            let top = SIZE.y - cancel.bottom() - 24.0;
            lists.push(SIZE.y - 2.0 * top - 142.0 - 88.0);
        }
        window.tabs.pop();
    }
    assert_eq!(lists, [184.0, 184.0, 168.0, 128.0, 88.0, 48.0]);
    window.active = None;
    window.settle();
    assert!(!window.state.memory.is_asking(), "its last tab was closed");
    assert!(window.state.memory.is_open());
}

#[test]
fn the_arrows_scroll_a_long_list_of_tabs() {
    let mut window = Window::open();
    for _ in 0..5 {
        window.tabs.push(atlas("guides"));
    }
    window.click("Unload Atlas from memory");
    let top = |window: &Window| window.at("Atlas Cover").top();
    let start = top(&window);
    window.press(Key::ArrowDown);
    assert_eq!(top(&window), start - 40.0);
    for _ in 0..5 {
        window.press(Key::ArrowDown);
    }
    assert_eq!(top(&window), start - (248.0 - 184.0));
    window.press(Key::ArrowUp);
    window.press(Key::ArrowUp);
    assert_eq!(top(&window), start);
}

#[test]
fn the_question_follows_the_memory_and_ends_with_its_project() {
    let mut window = Window::asking();
    window.usage = Some(usage(&[("atlas", 160), ("harbor", 38)]));
    window.settle();
    let text = "This closes its tab and frees 160 MB.";
    assert!(window
        .named
        .iter()
        .any(|(_, name, _)| name.starts_with(text)));
    window.usage = Some(usage(&[("harbor", 38)]));
    window.settle();
    assert!(!window.state.memory.is_asking() && !window.areas.iter().any(|name| name == QUESTION));
    assert!(window.state.memory.is_open());
    // Another connection.
    let mut window = Window::asking();
    window.usage = None;
    window.settle();
    assert!(!window.state.memory.is_asking() && !window.state.memory.is_open());
}

#[test]
fn a_key_that_is_held_raises_the_question_and_does_not_answer_it() {
    for key in [Key::Enter, Key::Space] {
        let mut window = Window::open();
        window.tab_to("Unload Atlas from memory");
        window.hold(key);
        assert!(window.state.memory.is_asking(), "{key:?}");
        assert_eq!(window.focus.as_deref(), Some("Cancel"));
        window.press(key);
        assert!(!window.state.memory.is_asking(), "{key:?}");
        assert!(window.unloaded().is_empty());
    }
}

#[test]
fn the_second_press_of_a_double_click_on_the_answer_opens_no_project() {
    let mut window = Window::open();
    let more = (0..6).map(|index| listed(&format!("p{index}"), "Another"));
    window.projects.as_mut().unwrap().extend(more);
    window.click("Unload Atlas from memory");
    let answer = window.at("Close tab and unload").center();
    window.time += 1.0;
    window.click_at(answer);
    assert_eq!(window.unloaded(), ["atlas"]);
    // It was the last tab: the library comes to the front, with a card where the button was.
    window.tabs.clear();
    window.active = None;
    window.usage = Some(usage(&[("harbor", 38)]));
    window.click_at(answer);
    assert!(window.actions.is_empty());
    window.time += 1.0;
    window.click_at(answer);
    assert!(matches!(window.actions[..], [Action::Open(_)]));
}

#[test]
fn the_second_press_of_a_double_click_on_an_answer_reaches_nothing_below() {
    // In a window of this height "Browse…" on the settings page is under the right part of the
    // button.
    let mut window = Window::asking();
    window.size.y = 1180.0;
    window.show_settings();
    let both = window.at("Close tab and unload");
    let both = both.intersect(window.at("Browse…"));
    assert!(
        both.is_positive(),
        "the page has moved: choose another height"
    );
    let at = both.center();
    window.time += 1.0;
    window.clicks_at(at, 2);
    assert_eq!(window.unloaded(), ["atlas"]);
    assert!(window.state.memory.is_open(), "it shows the new total");
    window.click_at(at);
    assert!(!window.state.memory.is_open(), "a later click is a new one");

    // The name of a frame on the board, under "Cancel" and under the dimmed window.
    for name in ["Cancel", "beside"] {
        let mut window = Window::asking();
        let at = match window.find(name) {
            Some(button) => button.center(),
            None => pos2(500.0, 200.0),
        };
        let labels = window.named.iter().filter(|(_, label, _)| label == "Card");
        let label = labels.map(|(_, _, rect)| rect.center());
        let by = at - label.max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        window.tabs[0].pan(by.x.into(), by.y.into());
        window.settle();
        window.time += 1.0;
        window.clicks_at(at, 2);
        assert!(!window.state.memory.is_asking() && window.state.memory.is_open());
        assert_eq!(window.tabs[0].selection(), None, "{name}");
    }
}
