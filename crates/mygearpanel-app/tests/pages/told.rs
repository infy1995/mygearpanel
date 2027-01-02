//! Checks what every page tells a program that reads it, such as a screen reader.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use mygearpanel_app::app::{self, Model, Msg, Page, WINDOW_SIZE};
use mygearpanel_app::control::ControlChange;
use mygearpanel_app::effects::EdgeLight;
use mygearpanel_app::gallery::GalleryMsg;
use mygearpanel_app::preferences::Preferences;
use mygearpanel_i18n::Language;
use mygearpanel_ui::tell::{Act, Description, Kind, Node, NodeId, Tone};
use mygearpanel_ui::{
    Element, InputEvent, Key, Point, Program, RecordingCanvas, Size, Theme, Typing,
};

use crate::layout::shown;
use crate::states::states;

/// Controls that rightly lack what a test asks for. An entry that no finding needs fails the
/// test, so the list does not get stale.
const KNOWN: &[Known] = &[
    // The gallery shows a bare slider and its field, without the row that names them.
    // So are its bare chart, gradient bar and time line.
    Known("name", &["gallery"], Kind::Picture, ""),
    Known("name", &["gallery"], Kind::Slider, ""),
    Known("name", &["gallery"], Kind::Number, ""),
    // Bars of which none is chosen have no value.
    Known("range", &["gallery"], Kind::Slider, "Steps"),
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
            // A key is called by the sign printed on it.
            let is_sign = node.telling.kind == Kind::Part;
            name.chars().count() == 1 && !is_sign || name.contains(['…', '\n'])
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
fn note_about_the_buttons_is_calm_news_and_its_link_says_what_it_closes() {
    let note = Language::English.strings().buttons_left_out;

    let news = news_of("mouse-buttons-left-out");

    let mut notes = news.iter().filter(|(_, _, text)| text == note);
    assert_eq!(
        notes.next().map(|news| news.1),
        Some(Tone::Polite),
        "{news:?}"
    );
    let page = page_of("mouse-buttons-left-out");
    let link = format!("Dismiss: {note}");
    assert!(names(&page).contains(&link.as_str()));
}

#[test]
fn recording_is_news_but_its_keys_are_not() {
    let strings = Language::English.strings();
    let told = |state| {
        let news = news_of(state).into_iter();
        // How the keyboard is and who controls it stand on every tab.
        let is_usual =
            |text: &str| text.ends_with(": connected") || text.starts_with(strings.settings_source);
        let news = news.filter(|news| news.1 != Tone::Over || !is_usual(&news.2));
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
            // A part lies in its drawing, which is what the mouse hits.
            if let Some(part) = around.filter(|it| it.telling.kind == Kind::Part) {
                around = part.parent.map(|parent| &page.nodes[parent]);
            } else {
                while let Some(inner) = around.filter(|it| !it.can.click) {
                    around = inner.parent.map(|parent| &page.nodes[parent]);
                }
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

/// Returns the names of the parts of the drawing on the state `state`, in `language`.
fn parts_of(language: Language, state: &str) -> Vec<String> {
    let mut all = described();
    let found = all.find(|(of, name, _)| *of == language && *name == state);
    let (_, _, description) = found.expect(state);
    let parts = description.nodes.into_iter();
    let parts = parts.filter(|node| kind_of(node.telling.kind) == "Part");
    parts.map(|node| node.telling.name).collect()
}

#[test]
fn changed_key_is_told_with_its_function() {
    let parts = parts_of(Language::English, "keyboard-macro-recorded");

    assert!(parts.iter().any(|name| name == "G1, Macro"), "{parts:#?}");
}

#[test]
fn key_without_a_change_is_told_by_name_only() {
    let parts = parts_of(Language::English, "keyboard-stored-keys");

    assert!(parts.iter().any(|name| name == "W"), "{parts:#?}");
}

#[test]
fn key_on_lighting_ends_with_its_color() {
    let parts = parts_of(Language::English, "keyboard-own-keys");

    let colors = Language::English.strings().color_names;
    let mut colored = parts.iter().filter(|name| {
        let last = name.rsplit(", ").next().unwrap_or_default();
        colors.contains(&last) || last.starts_with('#') || last == "Off"
    });
    assert!(colored.nth(50).is_some(), "{parts:#?}");
}

#[test]
fn every_part_that_takes_a_click_has_a_name() {
    check("part", |description| {
        let nodes = description.nodes.iter();
        let bad = nodes.filter(|node| {
            kind_of(node.telling.kind) == "Part"
                && (node.telling.name.is_empty() || !node.can.click && node.telling.enabled)
        });
        bad.map(|node| {
            let name = node.telling.name.clone();
            (node.telling.kind, name, format!("at {:?}", node.rect))
        })
        .collect()
    });
}

#[test]
fn battery_chart_is_one_sentence() {
    let page = page_of("battery-mouse");

    let chart = page
        .nodes
        .iter()
        .find(|node| node.telling.kind == Kind::Picture && node.telling.name == "Battery");
    let value = &chart.expect("a chart").telling.value;
    assert!(value.starts_with("now 85%, lowest "), "{value}");
    assert!(value.contains("from ") && value.contains(" to "), "{value}");
}

#[test]
fn macro_line_is_one_sentence() {
    let page = page_of("keyboard-macro-recorded");

    let name = Language::English.strings().macro_line;
    let line = page.nodes.iter().find(|node| node.telling.name == name);
    let value = &line.expect("a time line").telling.value;
    assert!(value.starts_with("keys: "), "{value}");
    assert!(value.ends_with(" seconds"), "{value}");
}

/// Returns the state `state` in English as a program, and its part called `name`.
fn told_part(state: &str, name: &str) -> (Program<Model, Msg>, Node) {
    let mut states = states(Language::English).into_iter();
    let model = states.find(|other| other.name == state).expect(state).model;
    let program = shown(&model, WINDOW_SIZE);
    let mut nodes = program.describe().nodes.into_iter();
    let found =
        nodes.find(|node| kind_of(node.telling.kind) == "Part" && node.telling.name == name);
    (program, found.expect(name))
}

#[test]
fn click_on_a_told_key_picks_it() {
    let (mut program, node) = told_part("keyboard-keys", "W");

    assert!(program.act(node.id, Act::Click, &mut RecordingCanvas::new()));

    let after = program.describe();
    let picked = after.nodes.iter().find(|other| other.id == node.id);
    assert_eq!(picked.and_then(|node| node.telling.is_on), Some(true));
    assert_eq!(after.focus, Some(node.id));
}

#[test]
fn arrow_key_moves_the_told_focus() {
    let (mut program, node) = told_part("keyboard-keys", "W");
    let mut text = RecordingCanvas::new();
    program.act(node.id, Act::Focus, &mut text);
    assert_eq!(program.describe().focus, Some(node.id));

    program.handle(InputEvent::Key(Key::Right), &mut text);

    let after = program.describe();
    let focused = after.nodes.iter().find(|node| after.focus == Some(node.id));
    assert_eq!(focused.map(|node| node.telling.name.as_str()), Some("E"));
}

#[test]
fn arrow_on_the_time_line_tells_the_picked_press() {
    let mut states = states(Language::English).into_iter();
    let found = states.find(|state| state.name == "keyboard-macro-recorded");
    let mut program = shown(&found.expect("a macro").model, WINDOW_SIZE);
    let name = Language::English.strings().macro_line;
    let mut text = RecordingCanvas::new();
    let mut nodes = program.describe().nodes.into_iter();
    let line = nodes.find(|node| node.telling.name == name);
    let line = line.expect("a time line").id;
    program.act(line, Act::Focus, &mut text);

    for expected in [
        "press 1 of 9, Backspace; keys: ",
        "press 2 of 9, Left Shift; keys: ",
    ] {
        program.handle(InputEvent::Key(Key::Right), &mut text);

        let mut nodes = program.describe().nodes.into_iter();
        let value = nodes
            .find(|node| node.id == line)
            .map(|node| node.telling.value);
        let value = value.expect("the time line stays");
        assert!(value.starts_with(expected), "{value}");
    }
}

/// Returns the model of the state `state` in `language`.
fn model_of(language: Language, state: &str) -> Model {
    let mut states = states(language).into_iter();
    states.find(|other| other.name == state).expect(state).model
}

/// Returns the state `state` in `language` as a program.
fn program_of(language: Language, state: &str) -> Program<Model, Msg> {
    shown(&model_of(language, state), WINDOW_SIZE)
}

/// Does `act` with the first node whose name starts with `name`.
fn act_on(program: &mut Program<Model, Msg>, name: &str, act: Act) {
    let mut nodes = program.describe().nodes.into_iter();
    let after = format!("{name}, ");
    let is_it = |it: &str| it == name || it.starts_with(&after);
    let node = nodes.find(|node| is_it(&node.telling.name));
    let node = node.unwrap_or_else(|| panic!("no {name:?}"));
    program.act(node.id, act, &mut RecordingCanvas::new());
}

/// Returns the names of the chosen nodes of `kind`.
fn chosen(program: &Program<Model, Msg>, kind: &str) -> Vec<String> {
    let nodes = program.describe().nodes.into_iter();
    let chosen =
        nodes.filter(|node| kind_of(node.telling.kind) == kind && node.telling.is_on == Some(true));
    // Without what is told after the name.
    let name = |node: Node| node.telling.name.split(", ").next().map(str::to_owned);
    chosen.filter_map(name).collect()
}

#[test]
fn select_of_a_chosen_key_leaves_it_and_two_end_with_the_last() {
    let mut keys = program_of(Language::English, "keyboard-keys");
    act_on(&mut keys, "W", Act::Select);
    act_on(&mut keys, "W", Act::Select);
    assert_eq!(chosen(&keys, "Part"), ["W"]);
    act_on(&mut keys, "E", Act::Select);
    assert_eq!(chosen(&keys, "Part"), ["E"]);

    let mut lights = program_of(Language::English, "keyboard-light-keys");
    act_on(&mut lights, "W", Act::Select);
    act_on(&mut lights, "W", Act::Select);
    assert_eq!(chosen(&lights, "Part"), ["W"]);
}

#[test]
fn several_keys_are_chosen_and_dropped_where_the_page_takes_several() {
    let mut program = program_of(Language::English, "keyboard-light-keys");
    let several = |program: &Program<Model, Msg>| {
        let mut nodes = program.describe().nodes.into_iter();
        let list = nodes.find(|node| kind_of(node.telling.kind) == "List");
        list.map(|node| node.telling.several)
    };
    assert_eq!(several(&program), Some(true));

    act_on(&mut program, "W", Act::Select);
    act_on(&mut program, "E", Act::Select);
    act_on(&mut program, "W", Act::Unselect);
    // It is not chosen, so there is nothing to drop.
    act_on(&mut program, "R", Act::Unselect);

    assert_eq!(chosen(&program, "Part"), ["E"]);
    let keys = program_of(Language::English, "keyboard-keys");
    assert_eq!(several(&keys), Some(false));
}

#[test]
fn part_at_a_point_is_the_one_that_a_click_picks() {
    let (mut with_ring, mut compared) = (0, 0);
    let english =
        described().filter(|(of, state, _)| *of == Language::English && *state != "gallery");
    for (_, state, page) in english {
        // Every part of the drawing of a headset and a mouse, and on a few drawings of a
        // keyboard the ring around the wheel, which has the wheel on it.
        let is_shapes = ["headset-sound", "mouse-buttons"].contains(&state);
        let has_ring = |node: &Node| node.telling.name.starts_with("Ring");
        let is_ringed = with_ring < 1 && page.nodes.iter().any(has_ring);
        if !is_shapes && !is_ringed {
            continue;
        }
        with_ring += usize::from(is_ringed);
        let parts = || {
            let nodes = page.nodes.iter();
            nodes.filter(|node| kind_of(node.telling.kind) == "Part")
        };
        let model = model_of(Language::English, state);
        let program = || shown(&model, WINDOW_SIZE);
        let start = program();
        let start = (chosen(&start, "Part"), chosen(&start, "Tab"));
        let picked =
            |program: &Program<Model, Msg>| (chosen(program, "Part"), chosen(program, "Tab"));
        for part in parts() {
            let rect = part.rect;
            // The middle of a key; a grid over a part of a picture, whose shape is not its
            // rectangle.
            let points: Vec<Point> = if is_shapes {
                let across = (0..3_u8).map(|x| rect.x + rect.width * (f32::from(x) + 0.5) / 3.0);
                across
                    .flat_map(|x| {
                        let down =
                            (0..4_u8).map(|y| rect.y + rect.height * (f32::from(y) + 0.5) / 4.0);
                        down.map(move |y| Point::new(x, y))
                    })
                    .collect()
            } else {
                vec![rect.center()]
            };
            for point in points {
                let is_shared = parts().filter(|other| other.rect.contains(point)).count() > 1;
                if !is_shapes && !is_shared {
                    continue;
                }
                let mut text = RecordingCanvas::new();
                let mut by_mouse = program();
                by_mouse.handle(InputEvent::PointerPressed(point), &mut text);
                by_mouse.handle(InputEvent::PointerReleased(point), &mut text);
                // Between the shapes the mouse picks nothing.
                if is_shapes && picked(&by_mouse) == start {
                    continue;
                }
                compared += 1;
                let told = page.at(point).expect("something is there").id;
                let mut by_program = program();
                by_program.act(told, Act::Click, &mut text);
                assert_eq!(
                    picked(&by_program),
                    picked(&by_mouse),
                    "{state} at {point:?}"
                );
            }
        }
    }
    assert!(with_ring > 0 && compared > 10, "{with_ring}, {compared}");
}

#[test]
fn wheel_set_to_another_work_is_told_with_it() {
    let strings = Language::English.strings();
    let mut program = program_of(Language::English, "keyboard-wheel");
    let part = |program: &Program<Model, Msg>| {
        let parts = program.describe().nodes.into_iter();
        let mut names = parts.filter(|node| kind_of(node.telling.kind) == "Part");
        let wheel = names.find(|node| node.telling.name.starts_with("Wheel"));
        wheel.map(|node| node.telling.name)
    };

    act_on(&mut program, strings.wheel_zoom, Act::Click);

    let expected = format!("Wheel, {}", strings.wheel_zoom);
    assert_eq!(part(&program), Some(expected));
    // The tile is told with its name and as chosen.
    assert!(chosen(&program, "Choice").contains(&strings.wheel_zoom.to_owned()));
}

#[test]
fn click_on_a_handle_of_a_gradient_chooses_its_color() {
    let mut program = program_of(Language::English, "keyboard-light-keys-blend");

    act_on(&mut program, "Color 2 of 3", Act::Click);

    assert!(chosen(&program, "Part").contains(&"Color 2 of 3".to_owned()));
}

#[test]
fn click_on_a_part_of_a_mouse_or_a_headset_opens_its_tab() {
    let strings = Language::English.strings();
    for (state, part, tab) in [
        ("mouse-buttons", "Sensor", strings.sensor),
        ("headset-sound", "Wheel", strings.controls),
    ] {
        let mut program = program_of(Language::English, state);

        act_on(&mut program, part, Act::Click);

        assert_eq!(chosen(&program, "Tab"), [tab], "{state}");
    }
}

#[test]
fn whole_seconds_of_a_macro_have_their_forms() {
    let told = |language: Language, millis| (language.strings().macro_told)(&["A"], 0, millis);

    assert_eq!(told(Language::Polish, 9_996), "klawisze: A; 10 sekund");
    assert_eq!(told(Language::Polish, 12_040), "klawisze: A; 12 sekund");

    assert_eq!(told(Language::Polish, 1_000), "klawisze: A; 1 sekunda");
    assert_eq!(told(Language::Polish, 2_000), "klawisze: A; 2 sekundy");
    assert_eq!(told(Language::Polish, 5_000), "klawisze: A; 5 sekund");
    assert_eq!(told(Language::Polish, 22_000), "klawisze: A; 22 sekundy");
    assert_eq!(told(Language::Polish, 2_500), "klawisze: A; 2,50 sekundy");
    assert_eq!(told(Language::English, 1_000), "keys: A; 1 second");
    assert_eq!(told(Language::English, 2_000), "keys: A; 2 seconds");
}

#[test]
fn edge_with_a_color_of_its_own_tells_it_while_the_keys_move() {
    let mut model = model_of(Language::English, "keyboard-effect-wave");
    let keyboard = model.device_views[0].key;
    let own = ControlChange::Edge(EdgeLight::Own);
    app::update(&mut model, Msg::ChangeControl(keyboard, own));

    let page = shown(&model, WINDOW_SIZE).describe();

    let names: Vec<&str> = page
        .nodes
        .iter()
        .map(|node| node.telling.name.as_str())
        .collect();
    assert!(names.contains(&"W"), "{names:#?}");
    for name in ["Wheel, ", "Logo, ", "Edge light 1, "] {
        assert!(
            names.iter().any(|told| told.starts_with(name)),
            "{name}: {names:#?}"
        );
    }
}

#[test]
fn nothing_that_the_rainbow_edge_moves_tells_a_color() {
    let parts = parts_of(Language::English, "keyboard-effect-edge-rainbow");
    // The keys stay as they are.
    assert!(
        parts.iter().any(|told| told.starts_with("W, ")),
        "{parts:#?}"
    );
    for name in ["Wheel", "Ring", "Logo", "Edge light 1"] {
        assert!(parts.iter().any(|told| told == name), "{name}: {parts:#?}");
    }
}

#[test]
fn key_of_a_moving_effect_does_not_tell_its_color() {
    let parts = parts_of(Language::English, "keyboard-effect-wave");

    assert!(parts.iter().any(|name| name == "W"), "{parts:#?}");
}

#[test]
fn punctuation_keys_are_told_in_words() {
    let parts = parts_of(Language::English, "keyboard-keys");
    for name in ["Backtick", "Minus", "Left bracket", "Num slash", "Num plus"] {
        assert!(parts.iter().any(|told| told == name), "{name}: {parts:#?}");
    }
    let parts = parts_of(Language::Polish, "keyboard-keys");
    for name in ["Równa się", "Prawy nawias kwadratowy", "Num gwiazdka"] {
        assert!(parts.iter().any(|told| told == name), "{name}: {parts:#?}");
    }
}

#[test]
fn battery_is_told_in_words() {
    let page = page_of("battery-mouse");
    let names = names(&page);
    let has = |start: &str| names.iter().any(|name| name.starts_with(start));
    assert!(has("from 100% to "), "{names:#?}");
    assert!(
        names
            .iter()
            .any(|name| name.starts_with("Since ") && name.ends_with("December")),
        "{names:#?}"
    );
    for (language, state, page) in described() {
        // The gallery shows parts on their own, also texts that no page of a device has.
        let nodes = page.nodes.iter().filter(|_| state != "gallery");
        for node in nodes {
            let name = &node.telling.name;
            let bad = ["% → ", "ok. ", "Ok. ", "min. "];
            assert!(
                !bad.iter().any(|bad| name.contains(bad)),
                "{state}, {language:?}: {name}"
            );
        }
    }
}

#[test]
fn line_of_keys_of_a_macro_is_left_to_its_time_line() {
    let page = page_of("keyboard-macro-recorded");

    let names = names(&page);
    assert!(!names.iter().any(|name| name.contains(" · ")), "{names:#?}");
}

#[test]
fn no_told_text_has_a_short_month() {
    let mut bad = BTreeMap::new();
    for (language, state, page) in described() {
        let strings = language.strings();
        // The gallery shows parts on their own, also texts that no page of a device has.
        let nodes = page.nodes.iter().filter(|_| state != "gallery");
        for node in nodes {
            let telling = &node.telling;
            for text in [&telling.name, &telling.value, &node.help] {
                let words: Vec<&str> = text
                    .split_whitespace()
                    .map(|word| word.trim_end_matches([',', ';']))
                    .collect();
                let is_short_month = words.windows(2).any(|pair| {
                    pair[0].parse::<u8>().is_ok()
                        && strings.months.contains(&pair[1])
                        && !strings.spoken_months.contains(&pair[1])
                });
                if is_short_month {
                    bad.entry(format!("{language:?} {text}")).or_insert(state);
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn selecting_or_unselecting_a_key_never_writes() {
    let ways = [
        "keyboard-light-keys",
        "keyboard-light-keys-blend",
        "keyboard-take-color",
        "keyboard-keys",
        "keyboard-stored-keys",
        "keyboard-key-not-chosen",
        "keyboard-stored-keys-choosing",
        "keyboard-snap-tap-new-pair",
        "mouse-buttons",
        "headset-sound",
    ];
    let mut writes = Vec::new();
    let states = states(Language::English);
    for name in ways {
        let state = states.iter().find(|state| state.name == name).expect(name);
        let written = Rc::new(RefCell::new(None));
        let recorded = written.clone();
        let update = move |model: &mut Model, msg| {
            let effect = app::update(model, msg);
            if !matches!(effect, app::Effect::None) {
                let mut told = format!("{effect:?}");
                told.truncate(40);
                recorded.borrow_mut().get_or_insert(told);
            }
        };
        let mut program = Program::new(state.model.clone(), update, app::view, Theme::dark());
        program.resize(WINDOW_SIZE, &mut RecordingCanvas::new());
        let page = program.describe();
        let parts = page
            .nodes
            .iter()
            .filter(|node| node.telling.kind == Kind::Part);
        // The first ones, some in the middle of the letters of a keyboard, and the handles of
        // a gradient.
        let parts: Vec<NodeId> = parts
            .enumerate()
            .filter(|(index, node)| {
                *index < 6 || (40..46).contains(index) || node.telling.name.starts_with("Color ")
            })
            .map(|(_, node)| node.id)
            .collect();
        assert!(!parts.is_empty(), "{name}");
        // A plain click on a stored key only picks it.
        let click = (name == "keyboard-stored-keys").then_some(Act::Click);
        // What is selected stays, so there is something to unselect.
        for act in click.into_iter().chain([Act::Select, Act::Unselect]) {
            for &id in &parts {
                program.act(id, act.clone(), &mut RecordingCanvas::new());
                if let Some(effect) = written.borrow_mut().take() {
                    writes.push(format!("{name}: {act:?} {id:?}: {effect}"));
                    break;
                }
            }
            let picked = chosen(&program, "Part");
            match (name, act) {
                // The handles of the gradient come after the keys.
                ("keyboard-light-keys-blend", Act::Select) => {
                    let handle = |name: &String| name.starts_with("Color ");
                    assert!(picked.iter().any(handle), "{picked:?}");
                }
                ("keyboard-light-keys", Act::Select) => assert!(picked.len() > 1, "{picked:?}"),
                ("keyboard-light-keys", Act::Unselect) => assert!(picked.is_empty(), "{picked:?}"),
                _ => {}
            }
        }
    }
    assert!(
        writes.is_empty(),
        "{}:\n{}",
        writes.len(),
        writes.join("\n")
    );
}

#[test]
fn test_tells_how_to_end_it_and_which_key_types_twice() {
    let strings = Language::English.strings();
    let doubles = "Double presses: E (2×), Space (1×)";

    let running = news_of("keyboard-key-test");
    let over = news_of("keyboard-key-test-over");

    let of = |tone| running.iter().filter(move |news| news.1 == tone);
    let urgent: Vec<_> = of(Tone::Urgent).map(|news| &*news.2).collect();
    assert_eq!(urgent, [doubles]);
    let how = of(Tone::Polite).find(|news| news.2 == strings.key_test_how);
    let (place, ..) = how.expect("how to end it");
    let end = over
        .iter()
        .find(|news| news.0 == *place)
        .expect("the result");
    assert_eq!(end.1, Tone::Over);
    assert!(end.2.contains(doubles), "{}", end.2);
    let unseen = "No press seen: F7, Num 5\n\
                  Not tested: F9, Pause, Caps Lock. Choose \"Default\" to test.\n\
                  Cannot be tested: Fn.";
    assert!(end.2.ends_with(unseen), "{}", end.2);

    let paused = news_of("keyboard-key-test-paused");
    assert!(
        paused
            .iter()
            .any(|news| news.0 == *place && news.2 == strings.key_test_paused)
    );
}

#[test]
fn key_of_the_drawing_says_whether_it_was_tested() {
    let page = page_of("keyboard-key-test");
    let said = names(&page);

    for name in [
        "Q, tested",
        "E, double press",
        "Fn, cannot be tested",
        "Num 5, no press seen",
    ] {
        assert!(said.contains(&name), "{name}: {said:#?}");
    }
    assert!(
        page.nodes
            .iter()
            .all(|node| node.telling.name != "Q, tested" || !node.can.click)
    );

    let page = page_of("keyboard-key-test-controlled");
    let said = names(&page);
    for name in [
        "G1, tested, signal only",
        "Caps Lock, tested, signal only",
        "Q, tested",
        "G3, no press seen",
        "Wheel, missing: left, press",
        "Volume roller, missing: quieter",
        "Fn, no press seen",
    ] {
        assert!(said.contains(&name), "{name}: {said:#?}");
    }
}

#[test]
fn test_tells_what_the_roller_did_not_do_yet() {
    let news = news_of("keyboard-key-test-controlled");
    let missing = "Volume roller, seen: louder. Missing: quieter. \
                   Turn slowly and stop between the ways.";
    assert!(
        news.iter()
            .any(|it| it.1 == Tone::Polite && it.2 == missing)
    );
}
