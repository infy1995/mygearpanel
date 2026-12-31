//! `docs/BUILDING_A_PAGE.md` says what the code has, and the two copies of each skill say the
//! same.
//!
//! In the guide every code span is a path, an option of the app, a sample of a device or a name
//! of the code, and it must exist. A file
//! without a folder is one of the app. The table "Elements" has every widget, and each of its
//! rows is true: its model files use what it names.

#![forbid(unsafe_code)]
#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "a test: what is not there fails it"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const GUIDE: &str = "docs/BUILDING_A_PAGE.md";
const APP: &str = "crates/mygearpanel-app/src";
const WIDGETS: &str = "crates/mygearpanel-ui/src/widget";
const OPTIONS: &str = "crates/mygearpanel-app/src/options.rs";

/// The widgets that the table does not offer, each with the reason.
const NO_ROW: &[(&str, &str)] = &[(
    "BatteryBadge",
    "the widget on the taskbar, which is no part of a page (docs/DESIGN.md, \"Battery badge\")",
)];

/// Endings that make a code span a path, also without a folder.
const FILE_ENDINGS: &[&str] = &["rs", "md", "ps1", "toml", "ini"];

/// Returns the root of the repository.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Returns the text of the file at `path` from the root, with LF line ends.
fn read(path: &str) -> String {
    let text = fs::read_to_string(root().join(path));
    let text = text.unwrap_or_else(|error| panic!("{path}: {error}"));
    text.replace("\r\n", "\n")
}

/// Returns every file below `dir`, by its path from `dir` with `/`.
fn files_below(dir: &Path) -> BTreeMap<String, PathBuf> {
    let mut found = BTreeMap::new();
    let mut folders = vec![(dir.to_owned(), String::new())];
    while let Some((folder, prefix)) = folders.pop() {
        let entries = fs::read_dir(&folder);
        let entries = entries.unwrap_or_else(|error| panic!("{}: {error}", folder.display()));
        for entry in entries {
            let entry = entry.expect("an entry of a folder");
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            if entry.path().is_dir() {
                folders.push((entry.path(), format!("{name}/")));
            } else {
                found.insert(name, entry.path());
            }
        }
    }
    found
}

/// Returns whether `text` is a name of the code, such as `shell`.
fn is_word(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// Returns the name at the start of `text`.
fn first_word(text: &str) -> &str {
    let end = text.find(|c: char| !(c.is_alphanumeric() || c == '_'));
    &text[..end.unwrap_or(text.len())]
}

/// Returns what `line` declares: an item, a variant of an enum or a field.
fn declared(line: &str) -> Option<&str> {
    let mut line = line.trim_start();
    for visibility in ["pub(crate) ", "pub(super) ", "pub "] {
        line = line.strip_prefix(visibility).unwrap_or(line);
    }
    if let Some(rest) = line.strip_prefix("const fn ") {
        return Some(first_word(rest));
    }
    let keywords = [
        "fn ",
        "struct ",
        "enum ",
        "trait ",
        "type ",
        "mod ",
        "const ",
        "static ",
        "macro_rules! ",
    ];
    if let Some(rest) = keywords.iter().find_map(|word| line.strip_prefix(word)) {
        return Some(first_word(rest));
    }
    let name = first_word(line);
    let rest = &line[name.len()..];
    let is_variant = name.starts_with(char::is_uppercase)
        && (rest.is_empty() || [",", "(", " {", " ="].iter().any(|it| rest.starts_with(it)));
    let is_field = rest.starts_with(": ");
    (!name.is_empty() && (is_variant || is_field)).then_some(name)
}

/// The names that the code declares.
struct Code {
    /// For each file of the crates: its name without `.rs`, and what it declares.
    files: Vec<(String, BTreeSet<String>)>,
    options: String,
    samples: String,
}

impl Code {
    fn read() -> Self {
        let crates = files_below(&root().join("crates"));
        let mut files = Vec::new();
        let mut samples = String::new();
        for (name, path) in crates {
            let Some(stem) = name.strip_suffix(".rs") else {
                continue;
            };
            let text = fs::read_to_string(&path).expect("a source file");
            if name.starts_with("mygearpanel-app/src/sample") {
                samples.push_str(&text);
            }
            let names = text.lines().filter_map(declared).map(str::to_owned);
            let stem = stem.rsplit('/').next().unwrap_or(stem);
            files.push((stem.to_owned(), names.collect()));
        }
        let options = read(OPTIONS);
        Self {
            files,
            options,
            samples,
        }
    }

    /// Returns whether `name` is declared, or `owner::name` is: in the file of the module
    /// `owner`, or in the file that declares the type `owner`.
    fn has(&self, name: &str) -> bool {
        let mut parts = name.trim_end_matches("()").rsplit("::");
        let member = parts.next().unwrap_or_default();
        match parts.next() {
            None => self.files.iter().any(|(_, names)| names.contains(member)),
            Some(owner) => self.files.iter().any(|(stem, names)| {
                (stem == owner || names.contains(owner)) && names.contains(member)
            }),
        }
    }
}

/// Returns whether `path` ends in `.ending`.
fn has_ending(path: &str, ending: &str) -> bool {
    Path::new(path).extension().is_some_and(|it| it == ending)
}

/// Returns whether the code span `span` is a path.
fn is_path(span: &str) -> bool {
    let ending = Path::new(span).extension().and_then(|it| it.to_str());
    span.contains(['/', '\\']) || ending.is_some_and(|it| FILE_ENDINGS.contains(&it))
}

/// Returns the path from the root that the code span `span` means.
fn from_root(span: &str) -> String {
    let span = span.replace('\\', "/");
    let span = span.trim_start_matches("./");
    if span.contains('/') || has_ending(span, "md") {
        span.to_owned()
    } else {
        format!("{APP}/{span}")
    }
}

/// Returns why the code span `span` is wrong, if it is.
fn wrong(code: &Code, span: &str) -> Option<String> {
    if span.starts_with("--") {
        let known = code.options.contains(&format!("\"{span}\""));
        return (!known).then(|| format!("no such option: {span}"));
    }
    if is_path(span) {
        let exists = root().join(from_root(span)).exists();
        return (!exists).then(|| format!("no such path: {span}"));
    }
    if code.samples.contains(&format!("\"{span}\"")) {
        return None;
    }
    let is_name = span.trim_end_matches("()").split("::").all(is_word);
    if !is_name {
        return Some(format!("neither a path nor a name: {span}"));
    }
    (!code.has(span)).then(|| format!("no such name: {span}"))
}

/// Returns why a line of a block of commands is wrong: a script that is not there, or an
/// option or a sample that the app does not take.
fn wrong_command(code: &Code, line: &str) -> Vec<String> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let scripts = words.iter().filter(|word| has_ending(word, "ps1"));
    let mut found: Vec<String> = scripts.filter_map(|word| wrong(code, word)).collect();
    let Some(app) = words.iter().position(|&word| word == "--") else {
        return found;
    };
    let options = &words[app + 1..];
    for (index, &word) in options.iter().enumerate() {
        if word.starts_with("--") {
            found.extend(wrong(code, word));
        }
        let value = options.get(index + 1);
        let sample = value.filter(|value| word == "--sample-devices" && !value.starts_with("--"));
        if let Some(sample) = sample
            && !code.samples.contains(&format!("\"{sample}\""))
        {
            found.push(format!("no such sample: {sample}"));
        }
    }
    found
}

/// Returns the code spans of a line.
fn spans(line: &str) -> impl Iterator<Item = &str> {
    line.split('`').skip(1).step_by(2)
}

/// Returns every code span and command of `guide` that names something that is not there.
fn wrong_names(code: &Code, guide: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut is_block = false;
    for line in guide.lines() {
        if line.starts_with("```") {
            is_block = !is_block;
        } else if is_block {
            found.extend(wrong_command(code, line));
        } else {
            found.extend(spans(line).filter_map(|span| wrong(code, span)));
        }
    }
    found
}

/// A row of the table "Elements".
struct Row<'a> {
    need: &'a str,
    uses: &'a str,
    models: &'a str,
}

/// Returns the rows of the table "Elements" of `guide`, below its head.
fn rows(guide: &str) -> Vec<Row<'_>> {
    let section = guide
        .lines()
        .skip_while(|line| *line != "## Elements")
        .skip(1)
        .take_while(|line| !line.starts_with("## "));
    let table = section.filter(|line| line.starts_with('|')).skip(2);
    table
        .map(|line| {
            let cells: Vec<&str> = line.trim_matches('|').split(" | ").collect();
            let [need, uses, models] = cells[..] else {
                panic!("not a row of the table: {line}");
            };
            Row {
                need: need.trim(),
                uses,
                models,
            }
        })
        .collect()
}

/// Returns the widgets: what `widget.rs` makes public and can turn into an `Element`.
fn widgets(widget_rs: &str, sources: &str) -> BTreeSet<String> {
    let exports = widget_rs.split("\npub use ").skip(1).filter_map(|rest| {
        let export = rest.split(';').next()?;
        export.split_once("::").map(|(_, names)| names)
    });
    let names = exports.flat_map(|names| names.trim_matches(['{', '}']).split(','));
    let sources: String = sources.split_whitespace().collect::<Vec<_>>().join(" ");
    let is_widget = |name: &&str| {
        sources.split("From<").skip(1).any(|rest| {
            let header = rest.split('{').next().unwrap_or_default();
            first_word(header) == *name && header.contains("for Element<")
        })
    };
    let names = names.map(str::trim).filter(is_widget);
    names.map(str::to_owned).collect()
}

/// Returns the widgets of the code.
fn all_widgets() -> BTreeSet<String> {
    let sources: String = files_below(&root().join(WIDGETS))
        .values()
        .map(|path| fs::read_to_string(path).expect("a source file"))
        .collect();
    widgets(&read(&format!("{WIDGETS}.rs")), &sources)
}

/// Returns the widgets that no row of `guide` offers, and what [`NO_ROW`] says wrongly.
fn missing_widgets(widgets: &BTreeSet<String>, guide: &str) -> Vec<String> {
    let offered: BTreeSet<&str> = rows(guide)
        .iter()
        .flat_map(|row| spans(row.uses))
        .map(first_word)
        .collect();
    let mut found = Vec::new();
    for widget in widgets {
        let is_excepted = NO_ROW.iter().any(|(name, _)| name == widget);
        match (offered.contains(widget.as_str()), is_excepted) {
            (false, false) => found.push(format!("no row for the widget {widget}")),
            (true, true) => found.push(format!("{widget} has a row and an exception")),
            _ => {}
        }
    }
    let gone = NO_ROW.iter().filter(|(name, _)| !widgets.contains(*name));
    found.extend(gone.map(|(name, _)| format!("an exception for {name}, which is no widget")));
    found
}

/// Returns whether `text` has `word` as a whole name.
fn has_word(text: &str, word: &str) -> bool {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|it| it == word)
}

/// Returns `text` of a source file without its comments and its tests.
fn without_comments(text: &str) -> String {
    let code = text
        .split("#[cfg(test)]\nmod tests")
        .next()
        .unwrap_or_default();
    let lines = code.lines().map(|line| {
        if line.trim_start().starts_with("//") {
            ""
        } else {
            line.split(" // ").next().unwrap_or_default()
        }
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Returns what a row of `guide` names and none of its model files uses.
fn unused_in_models(code: &Code, guide: &str) -> Vec<String> {
    let mut found = Vec::new();
    for row in rows(guide) {
        let files = spans(row.models)
            .filter(|span| is_path(span))
            .map(from_root)
            .filter(|path| root().join(path).is_file());
        let text: String = files.map(|path| without_comments(&read(&path))).collect();
        let names = spans(row.uses).filter(|span| {
            let is_sample = code.samples.contains(&format!("\"{span}\""));
            !is_path(span) && !span.starts_with("--") && !is_sample
        });
        for span in names {
            let name = span.trim_end_matches("()").rsplit("::").next();
            if !has_word(&text, name.unwrap_or(span)) {
                found.push(format!("{}: its model files do not use {span}", row.need));
            }
        }
    }
    found
}

/// Returns the files of the skills below `folder` with their texts.
fn skills(folder: &str) -> BTreeMap<String, String> {
    let files = files_below(&root().join(folder));
    files
        .into_keys()
        .map(|name| {
            let text = read(&format!("{folder}/{name}"));
            (name, text)
        })
        .collect()
}

/// Returns the files that are not the same in both copies of the skills.
fn skill_differences<'a>(
    one: &'a BTreeMap<String, String>,
    other: &'a BTreeMap<String, String>,
) -> BTreeSet<&'a String> {
    let names = one.keys().chain(other.keys());
    names
        .filter(|name| one.get(*name) != other.get(*name))
        .collect()
}

#[test]
fn page_guide_has_a_row_for_every_widget() {
    let found = missing_widgets(&all_widgets(), &read(GUIDE));

    assert!(found.is_empty(), "{GUIDE}:\n{}", found.join("\n"));
}

#[test]
fn page_guide_names_only_what_is_there() {
    let found = wrong_names(&Code::read(), &read(GUIDE));

    assert!(found.is_empty(), "{GUIDE}:\n{}", found.join("\n"));
}

#[test]
fn page_guide_points_at_files_that_use_what_it_names() {
    let found = unused_in_models(&Code::read(), &read(GUIDE));

    assert!(found.is_empty(), "{GUIDE}:\n{}", found.join("\n"));
}

#[test]
fn page_guide_skills_are_the_same_for_every_agent() {
    let one = skills(".agents/skills");
    let other = skills(".claude/skills");

    assert!(!one.is_empty());
    assert_eq!(skill_differences(&one, &other), BTreeSet::new());
}

#[test]
fn page_guide_widgets_are_what_turns_into_an_element() {
    let exports = "mod a;\n\npub use a::{Plain, Shown, Wrapped};\npub(crate) use a::Hidden;\n";
    let sources = "impl<Msg> From<Shown> for Element<Msg> {}\n\
                   impl<Msg: 'static> From<Wrapped<Msg>>\n    for Element<Msg> {}\n\
                   impl<Msg> From<Hidden> for Element<Msg> {}\n\
                   impl From<Plain> for String {}\n";

    let found = widgets(exports, sources);

    assert_eq!(
        found,
        BTreeSet::from(["Shown".to_owned(), "Wrapped".to_owned()])
    );
    let real = all_widgets();
    for name in ["Card", "Switch", "Tabs", "MenuItem", "Toggles"] {
        assert!(real.contains(name), "{name}: {real:?}");
    }
    assert!(!real.contains("Surface"), "{real:?}");
}

#[test]
fn page_guide_notices_a_widget_without_a_row() {
    let guide = read(GUIDE);
    let without: Vec<&str> = guide
        .lines()
        .filter(|line| !(line.starts_with('|') && line.contains("`Equalizer`")))
        .collect();

    let found = missing_widgets(&all_widgets(), &without.join("\n"));

    assert_eq!(found, ["no row for the widget Equalizer"]);
}

#[test]
fn page_guide_notices_what_is_not_there() {
    let code = Code::read();
    let guide = "`app.rs` `scripts/check.ps1` `Element::under_head` `device_page::head` `--gallery`\n\
                 `nowhere.rs` `docs/GONE.md` `Element::sidebar` `gone_name` `--gone` `two words`\n\
                 ```\n\
                 cargo run -p mygearpanel-app -- --sample-devices gone --wrong\n\
                 .\\scripts\\gone.ps1\n\
                 ```\n";

    let found = wrong_names(&code, guide);

    assert_eq!(
        found,
        [
            "no such path: nowhere.rs",
            "no such path: docs/GONE.md",
            "no such name: Element::sidebar",
            "no such name: gone_name",
            "no such option: --gone",
            "neither a path nor a name: two words",
            "no such sample: gone",
            "no such option: --wrong",
            "no such path: .\\scripts\\gone.ps1",
        ]
    );
}

#[test]
fn page_guide_notices_a_model_file_that_does_not_use_the_element() {
    let guide = "## Elements\n\n| Need | Use | Model file |\n| - | - | - |\n\
                 | bands | `Equalizer` | `headset_page.rs` |\n\
                 | levels | `Equalizer` | `mouse_page.rs` |\n\
                 | several | `Equalizer` and `Toggles` | `headset_page.rs` |\n";

    assert_eq!(
        unused_in_models(&Code::read(), guide),
        [
            "levels: its model files do not use Equalizer",
            "several: its model files do not use Toggles",
        ]
    );
}

#[test]
fn page_guide_does_not_count_comments_and_tests_as_use() {
    let source = "//! `One`\n/// `Two`\nlet a = Three; // Four\n#[cfg(test)]\nmod tests { Five }\n";

    let code = without_comments(source);

    for (name, is_used) in [
        ("One", false),
        ("Two", false),
        ("Three", true),
        ("Four", false),
        ("Five", false),
    ] {
        assert_eq!(has_word(&code, name), is_used, "{name}");
    }
}

#[test]
fn page_guide_notices_a_changed_copy_of_a_skill() {
    let one = skills(".agents/skills");
    let mut changed = one.clone();
    let name = one.keys().next().expect("a skill").clone();
    changed.entry(name.clone()).or_default().push('x');

    assert_eq!(skill_differences(&one, &changed), BTreeSet::from([&name]));
    changed.remove(&name);
    assert_eq!(skill_differences(&one, &changed), BTreeSet::from([&name]));
}
