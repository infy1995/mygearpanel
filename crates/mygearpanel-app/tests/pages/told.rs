//! Checks what every page tells a program that reads it, such as a screen reader.

use std::collections::HashSet;

use mygearpanel_app::app::{self, Model, Msg, Page, WINDOW_SIZE};
use mygearpanel_app::gallery::GalleryMsg;
use mygearpanel_app::preferences::Preferences;
use mygearpanel_i18n::Language;
use mygearpanel_ui::tell::{Description, Kind, Node, NodeId, Tone};
use mygearpanel_ui::{Element, InputEvent, RecordingCanvas, Size, Typing};

use crate::layout::shown;
use crate::states::states;

/// Controls that rightly lack what a test asks for. An entry that no finding needs fails the
/// test, so the list does not get stale.
const KNOWN: &[Known] = &[
    // Charts, the gradient bar and the time line of a macro: they are named with their parts.
    Known("name", PICTURES, Kind::Picture, ""),
    // The gallery shows a bare slider and its field, without the row that names them.
    Known("name", &["gallery"], Kind::Slider, ""),
    Known("name", &["gallery"], Kind::Number, ""),
    // Bars of which none is chosen have no value.
    Known("range", &["gallery"], Kind::Slider, "Steps"),
];

/// The states with a chart, the gradient bar or the time line of a macro, and the gallery.
const PICTURES: &[&str] = &[
    "battery-headset",
    "battery-mouse",
    "battery-mouse-charging",
    "battery-mouse-day",
    "battery-mouse-first-days",
    "battery-mouse-low",
    "battery-mouse-month",
    "battery-mouse-moved",
    "battery-mouse-off",
    "gallery",
    "keyboard-asleep",
    "keyboard-blend",
    "keyboard-light-keys-blend",
    "keyboard-macro-press",
    "keyboard-macro-recorded",
    "keyboard-macro-replay",
    "keyboard-macro-times",
    "keyboard-own-blend",
    "keyboard-own-keys",
    "keyboard-take-color",
    "keyboard-wireless",
    "keyboard-wireless-charging",
];

/// The test, the states (none for any), the kind and the name of a [`KNOWN`] control.
#[derive(Debug)]
struct Known(&'static str, &'static [&'static str], Kind, &'static str);

/// How many findings a failing test prints.
const PRINTED: usize = 60;

/// Returns what every state of the app and the gallery say, in every language.
fn described() -> impl Iterator<Item = (Language, &'static str, Description)> {
    Language::ALL.into_iter().flat_map(|language| {
        let gallery = Model::new(Page::Gallery, language, Vec::new(), Preferences::default());
        let pages = states(language)
            .into_iter()
            .map(|state| (state.name, state.model))
            .chain([("gallery", gallery)]);
        pages.map(move |(name, model)| (language, name, shown(&model, WINDOW_SIZE).describe()))
    })
}

/// Returns whether `node` is something to use.
fn is_control(node: &Node) -> bool {
    let can = node.can;
    let is_used = can.click || can.focus || can.number || can.text;
    is_used
        || matches!(
            node.telling.kind,
            Kind::Button
                | Kind::Switch
                | Kind::Choice
                | Kind::Tab
                | Kind::MenuItem
                | Kind::Slider
                | Kind::Number
                | Kind::Field
        )
}

/// Returns `kind` as a text, to keep it in a set.
fn kind_of(kind: Kind) -> String {
    format!("{kind:?}")
}

/// Fails with what `check` finds on the pages, but for the `KNOWN` ones of `what`.
fn check(what: &str, check: impl Fn(&Description) -> Vec<(Kind, String, String)>) {
    let mut problems = Vec::new();
    let mut seen = vec![false; KNOWN.len()];
    // Most states show the same controls, so each finding is printed once.
    let mut found = HashSet::new();
    for (language, state, description) in described() {
        for (kind, name, detail) in check(&description) {
            let known = KNOWN.iter().position(|known| {
                known.0 == what
                    && (known.1.is_empty() || known.1.contains(&state))
                    && known.2 == kind
                    && known.3 == name
            });
            match known {
                Some(index) => seen[index] = true,
                None if found.insert((kind_of(kind), name.clone(), detail.clone())) => {
                    problems.push(format!("{state}, {language:?}: {kind:?} {name:?} {detail}"));
                }
                None => {}
            }
        }
    }
    for (known, seen) in KNOWN.iter().zip(seen) {
        if known.0 == what && !seen {
            problems.push(format!("gone, remove it from KNOWN: {known:?}"));
        }
    }
    let more = problems.len().saturating_sub(PRINTED);
    problems.truncate(PRINTED);
    assert!(
        problems.is_empty(),
        "{}\nand {more} more",
        problems.join("\n")
    );
}

#[test]
fn every_control_is_told_with_a_name_and_a_kind() {
    check("name", |description| {
        let nodes = description.nodes.iter().enumerate();
        let bad = nodes.filter(|(_, node)| {
            let telling = &node.telling;
            is_control(node)
                && (telling.name.is_empty() || matches!(telling.kind, Kind::Nothing | Kind::Text))
        });
        bad.map(|(at, node)| {
            let detail = format!(
                "value {:?} after {:?}",
                node.telling.value,
                description.nodes[at.saturating_sub(3)..at]
                    .iter()
                    .map(|node| node.telling.name.as_str())
                    .collect::<Vec<_>>()
            );
            (node.telling.kind, node.telling.name.clone(), detail)
        })
        .collect()
    });
}

#[test]
fn sample_of_a_color_is_a_picture_also_while_it_is_disabled() {
    let mut found = [false, false];
    for (_, state, description) in described().filter(|(_, state, _)| *state != "gallery") {
        let tellings: Vec<_> = description.nodes.iter().map(|node| &node.telling).collect();
        for pair in tellings.windows(2) {
            let (sample, code) = (pair[0], pair[1]);
            if code.kind == Kind::Field && code.value.starts_with('#') {
                assert_eq!(sample.kind, Kind::Picture, "{state}");
                found[usize::from(code.enabled)] = true;
            }
        }
    }
    assert_eq!(found, [true, true], "disabled and enabled");
}

#[test]
fn cross_of_the_text_field_in_the_gallery_has_a_name() {
    let language = Language::English;
    let mut gallery = Model::new(Page::Gallery, language, Vec::new(), Preferences::default());
    app::update(
        &mut gallery,
        Msg::Gallery(GalleryMsg::Type(Typing::Character('a'))),
    );

    let nodes = shown(&gallery, WINDOW_SIZE).describe().nodes;

    let name = language.strings().clear_text;
    let mut buttons = nodes
        .iter()
        .filter(|node| node.telling.kind == Kind::Button);
    assert!(buttons.any(|node| node.telling.name == name));
}

#[test]
fn every_slider_has_a_range_and_a_value() {
    check("range", |description| {
        let sliders = description.nodes.iter().map(|node| &node.telling);
        let bad = sliders
            .filter(|it| it.kind == Kind::Slider && (it.range.is_none() || it.value.is_empty()));
        bad.map(|it| (it.kind, it.name.clone(), format!("value {:?}", it.value)))
            .collect()
    });
}

/// Returns whether `node` is the title of the gallery.
fn is_gallery_title(node: &Node) -> bool {
    let mut titles = Language::ALL
        .into_iter()
        .map(|language| language.strings().gallery_title);
    node.telling.kind == Kind::Heading(1) && titles.any(|title| node.telling.name == title)
}

#[test]
fn no_two_controls_have_one_name_and_kind() {
    check("twice", |description| {
        // The gallery shows most widgets several times, on purpose.
        if description.nodes.iter().any(is_gallery_title) {
            return Vec::new();
        }
        let mut seen = Vec::new();
        let mut twice = Vec::new();
        for node in description.nodes.iter().filter(|node| is_control(node)) {
            let key = (node.telling.name.as_str(), node.telling.kind);
            if seen.contains(&key) {
                twice.push((key.1, key.0.to_owned(), "twice".to_owned()));
            }
            seen.push(key);
        }
        twice
    });
}

#[test]
fn no_serial_number_is_told() {
    // No device of the app has one to show: a long run of hex digits would be one.
    check("serial", |description| {
        let texts = description.nodes.iter().flat_map(|node| {
            let news = node.news.as_ref().map(|news| news.text.as_str());
            [&*node.telling.name, &*node.telling.value, &*node.help]
                .into_iter()
                .chain(news)
        });
        let bad = texts.filter(|text| {
            text.split(|c: char| !c.is_ascii_hexdigit())
                .any(|run| run.len() >= 8 && run.chars().any(|c| c.is_ascii_digit()))
        });
        bad.map(|text| (Kind::Text, text.to_owned(), String::new()))
            .collect()
    });
}

#[test]
fn no_name_is_cut_or_a_short_form() {
    check("short", |description| {
        let names = description.nodes.iter().filter(|node| is_control(node));
        let bad = names.filter(|node| {
            let name = &node.telling.name;
            name.chars().count() == 1 || name.contains(['…', '\n'])
        });
        bad.map(|node| {
            let name = node.telling.name.clone();
            (node.telling.kind, name, String::new())
        })
        .collect()
    });
}

/// Returns what the state `state` says in English.
fn page_of(state: &str) -> Description {
    let (_, _, description) = described()
        .find(|(language, name, _)| *language == Language::English && *name == state)
        .expect(state);
    description
}

/// Returns the names of `description` in the order of the page.
fn names(description: &Description) -> Vec<&str> {
    let names = description
        .nodes
        .iter()
        .map(|node| node.telling.name.as_str());
    names.collect()
}

/// Asserts that `description` tells the `expected` names in this order, among others.
fn assert_in_order(description: &Description, expected: &[&str]) {
    let names = names(description);
    let mut rest = names.iter();
    for name in expected {
        assert!(
            rest.any(|told| told == name),
            "no {name:?} in order in {names:#?}"
        );
    }
}

#[test]
fn desk_control_says_its_device() {
    let desk = page_of("desk-six");

    assert_in_order(
        &desk,
        &["Brightness, K100 RGB (1)", "Brightness, K100 RGB (2)"],
    );
}

#[test]
fn choice_says_its_group() {
    assert_in_order(&page_of("battery-0"), &["Sensitivity (DPI), 1600"]);
    assert_in_order(&page_of("keyboard-blend"), &["Profile, 1"]);
}

#[test]
fn ready_colors_are_told_as_words() {
    let page = page_of("keyboard-lighting-static");

    let colors = [
        "red",
        "orange",
        "yellow",
        "green",
        "light blue",
        "blue",
        "purple",
        "white",
        "Off",
    ];
    let expected = colors.map(|color| format!("Preset colors, {color}"));
    assert_in_order(&page, &expected.each_ref().map(String::as_str));
}

#[test]
fn page_is_told_in_its_order() {
    // The bar, the head, the drawing, the tabs and the options.
    assert_in_order(
        &page_of("battery-0"),
        &[
            "Desk",
            "PRO X SUPERLIGHT 2",
            "Drawing: PRO X SUPERLIGHT 2",
            "Sensor",
            "Sensitivity (DPI)",
        ],
    );
    // The head, then the drawing, the name with its state and the control of each device.
    assert_in_order(
        &page_of("desk-two"),
        &[
            "Desk",
            "Open K100 RGB",
            "K100 RGB",
            "Brightness, K100 RGB",
            "Open PRO X SUPERLIGHT 2",
            "PRO X SUPERLIGHT 2",
            "Sensitivity (DPI), PRO X SUPERLIGHT 2, 400",
        ],
    );
}

/// Returns the news of the state `state` in English, with the place of each.
fn news_of(state: &str) -> Vec<(NodeId, Tone, String)> {
    let nodes = page_of(state).nodes.into_iter();
    nodes
        .filter_map(|node| node.news.map(|news| (node.id, news.tone, news.text)))
        .collect()
}

#[test]
fn silent_device_and_its_return_are_news_of_one_place() {
    let silent = news_of("not-connected");
    let answering = news_of("battery-100");

    let [(place, Tone::Polite, text)] = &silent[..] else {
        panic!("{silent:?}");
    };
    assert_eq!(text, "PRO X SUPERLIGHT 2: not answering. Move the mouse");
    let back = "PRO X SUPERLIGHT 2: connected".to_owned();
    assert_eq!(answering, [(*place, Tone::Over, back)]);
}

#[test]
fn failure_is_urgent_news() {
    let news = news_of("device-failure");

    let urgent: Vec<_> = news.iter().filter(|news| news.1 == Tone::Urgent).collect();
    let [(_, _, text)] = &urgent[..] else {
        panic!("{news:?}");
    };
    assert!(text.starts_with("Could not change"), "{text}");
}

#[test]
fn recording_is_news_but_its_keys_are_not() {
    let strings = Language::English.strings();
    let told = |state| {
        let news = news_of(state).into_iter();
        let news = news.filter(|news| news.1 != Tone::Over || !news.2.ends_with(": connected"));
        news.collect::<Vec<_>>()
    };

    let recording = told("keyboard-macro-recording");
    let recorded = told("keyboard-macro-recorded");

    let [(place, Tone::Polite, text)] = &recording[..] else {
        panic!("{recording:?}");
    };
    assert_eq!(text, strings.recording_hint);
    assert_eq!(
        recorded,
        [(*place, Tone::Over, strings.recording_ended.to_owned())]
    );
}

/// Returns whether a node of the state `state` is told with `name` and `value`.
#[track_caller]
fn assert_told(state: &str, name: &str, value: &str) {
    let page = page_of(state);
    let told = page.nodes.iter().map(|node| &node.telling);
    let told: Vec<_> = told.map(|it| (&*it.name, &*it.value)).collect();
    assert!(told.contains(&(name, value)), "{state}: {told:#?}");
}

#[test]
fn close_button_says_what_it_closes() {
    let page = page_of("device-failure");

    let closes = names(&page)
        .into_iter()
        .any(|name| name.starts_with("Dismiss: Could not change"));
    assert!(closes, "{:#?}", names(&page));
}

#[test]
fn undo_of_a_setting_says_what_comes_back() {
    let head = "Back to: lift-off distance";

    let names_of = |state| {
        let page = page_of(state);
        let undo = names(&page).into_iter().find(|name| name.contains(head));
        undo.map(str::to_owned).expect(state)
    };

    assert!(names_of("mouse-undo").starts_with(head));
    let desk = names_of("desk-undo");
    assert!(desk.starts_with("PRO X SUPERLIGHT 2, Back to: "), "{desk}");
}

#[test]
fn count_of_the_selected_parts_says_what_a_click_does() {
    let page = page_of("keyboard-light-keys-picked");

    let deselects = names(&page)
        .into_iter()
        .any(|name| name.starts_with("Deselect, ") && name.ends_with(" selected"));
    assert!(deselects, "{:#?}", names(&page));
}

#[test]
fn low_battery_is_told_in_words() {
    assert_told("battery-0", "PRO X SUPERLIGHT 2", "Battery: low, 0%");
}

#[test]
fn no_value_is_a_sign_or_the_name_once_more() {
    check("value", |description| {
        let told = description.nodes.iter().map(|node| &node.telling);
        let bad = told
            .filter(|it| !it.value.is_empty() && (it.value == it.name || it.value.contains('×')));
        bad.map(|it| (it.kind, it.name.clone(), format!("value {:?}", it.value)))
            .collect()
    });
}

#[test]
fn brightness_of_a_color_is_told_in_percent() {
    let page = page_of("keyboard-lighting-static");
    let name = Language::English.strings().color_brightness;
    let mut told = page.nodes.iter().map(|node| &node.telling);

    let brightness = told.find(|it| it.name == name).expect(name);

    assert!(brightness.value.ends_with('%'), "{}", brightness.value);
}

#[test]
fn same_failure_again_is_news_again() {
    let mut model = states(Language::English)
        .into_iter()
        .find(|state| state.name == "device-failure")
        .expect("device-failure")
        .model;
    let news = |model: &Model| {
        let nodes = shown(model, WINDOW_SIZE).describe().nodes.into_iter();
        nodes
            .filter_map(|node| node.news)
            .filter(|news| news.tone == Tone::Urgent)
            .collect::<Vec<_>>()
    };
    let first = news(&model);
    let failure = model.failures[0].failure;

    app::update(&mut model, Msg::ApplyFailed(failure));

    assert_ne!(news(&model), first);
}

#[test]
fn failed_update_is_urgent_news() {
    for state in [
        "settings-error",
        "settings-update-failed",
        "settings-not-updated",
    ] {
        let news = news_of(state);

        assert!(
            news.iter()
                .any(|news| news.1 == Tone::Urgent && !news.2.is_empty()),
            "{state}: {news:?}"
        );
    }
}

#[test]
fn every_enabled_control_can_be_used_by_a_program() {
    check("use", |page| {
        let unusable = page.nodes.iter().filter(|node| {
            let can = node.can;
            let is_used = can.click || can.focus || can.number || can.text;
            is_control(node) && node.telling.enabled && !is_used
        });
        let found = unusable.map(|node| {
            let telling = &node.telling;
            (telling.kind, telling.name.clone(), "has no key".to_owned())
        });
        found.collect()
    });
}

#[test]
fn every_node_has_an_id_of_its_own() {
    check("id", |page| {
        let mut ids = HashSet::new();
        let twins = page.nodes.iter().filter(|node| !ids.insert(node.id));
        let found = twins.map(|node| {
            let telling = &node.telling;
            let detail = "has the id of another node".to_owned();
            (telling.kind, telling.name.clone(), detail)
        });
        found.collect()
    });
}

#[test]
fn nothing_is_seen_in_a_minimized_window() {
    let mut text = RecordingCanvas::new();
    let mut seen = Vec::new();
    for state in states(Language::English) {
        let mut program = shown(&state.model, WINDOW_SIZE);
        // Windows gives such a window no size.
        program.resize(Size::ZERO, &mut text);
        let page = program.describe();
        let nodes = page.nodes.into_iter().filter(|node| node.seen.is_some());
        seen.extend(nodes.map(|node| (state.name, node.telling.name, node.rect)));
    }
    assert!(
        seen.is_empty(),
        "{}: {:?}",
        seen.len(),
        &seen[..seen.len().min(9)]
    );
}

#[test]
fn control_at_a_point_of_a_scrolled_page_is_the_one_that_a_click_uses() {
    let mut text = RecordingCanvas::new();
    let mut problems = Vec::new();
    let mut scrolled = 0;
    for state in states(Language::English) {
        let mut program = shown(&state.model, WINDOW_SIZE);
        let Some(region) = program
            .root()
            .regions()
            .last()
            .and_then(|it| it.scroll_view())
        else {
            continue;
        };
        program.handle(InputEvent::PointerMoved(region.center()), &mut text);
        let before = program.scrolls().to_vec();
        program.handle(InputEvent::Wheel { notches: -1.0 }, &mut text);
        scrolled += usize::from(program.scrolls() != before);

        let root = program.root();
        let page = program.describe();
        for node in page
            .nodes
            .iter()
            .filter(|node| node.can.click && node.telling.enabled)
        {
            let point = node.rect.center();
            // An open help text takes no click, and its button tells it.
            let help = root.open_popup().filter(|_| root.hit_test(point).is_none());
            if help.is_some_and(|help| help.rect().contains(point)) {
                continue;
            }
            let clicked = root
                .hit_test(point)
                .and_then(|id| root.find(id))
                .map(Element::rect);
            let told = page.at(point);
            let mut around = told;
            while let Some(inner) = around.filter(|it| !it.can.click) {
                around = inner.parent.map(|parent| &page.nodes[parent]);
            }
            if clicked != around.map(|it| it.rect) {
                let found = told.map(|it| &it.telling.name);
                problems.push(format!("{}: {:?} at {point:?}", state.name, found));
            }
        }
    }
    assert!(scrolled > 10, "{scrolled} states scroll");
    let count = problems.len();
    problems.truncate(PRINTED);
    assert!(count == 0, "{count}:\n{}", problems.join("\n"));
}

#[test]
fn battery_level_is_told_with_its_word() {
    // The head and the bar.
    assert_told("battery-mouse", "PRO X SUPERLIGHT 2", "battery 85%");
    let in_bar = "Wireless receiver, battery 85%";
    assert_told("battery-mouse", "PRO X SUPERLIGHT 2", in_bar);
    // The desk.
    assert_told("desk-two", "PRO X SUPERLIGHT 2", in_bar);
    let charging = "battery 60%, charging";
    assert_told("battery-mouse-charging", "PRO X SUPERLIGHT 2", charging);
}
