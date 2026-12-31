//! The app has no colors and no sizes of its own: it takes every look from the theme.
//! This reads its sources, without their tests, and looks for literal ones.

#![forbid(unsafe_code)]
#![expect(clippy::expect_used, reason = "a test: what is not there fails it")]

use std::fs;
use std::path::{Path, PathBuf};

/// A literal that has a reason to be there.
struct Exception {
    /// The file, from `src`.
    file: &'static str,
    /// The line it is on, without its indent; `None` for every line of the file.
    line: Option<&'static str>,
    /// Why it is no look of the app.
    reason: &'static str,
}

const EXCEPTIONS: &[Exception] = &[
    Exception {
        file: "gallery.rs",
        line: None,
        reason: "the gallery shows the widgets with sample colors and sizes",
    },
    Exception {
        file: "keyboard_page.rs",
        line: Some("Color::rgba(color.r, color.g, color.b, 255)"),
        reason: "the color of a device, turned into one that can be painted",
    },
];

/// Returns every source file below `folder`.
fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).expect("a folder of sources") {
        let path = entry.expect("an entry of the folder").path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

/// Returns how `line` is indented.
fn indent(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

/// Returns `source` with an empty line for every comment and every line of an item that is
/// only built for tests. Relies on the formatting of rustfmt: an item ends where its
/// indent is back.
fn without_tests(source: &str) -> String {
    let mut lines = source.lines();
    let mut kept = String::new();
    while let Some(line) = lines.next() {
        if line.trim() != "#[cfg(test)]" {
            if !line.trim_start().starts_with("//") {
                kept.push_str(line);
            }
            kept.push('\n');
            continue;
        }
        kept.push('\n');
        let outer = indent(line);
        let mut is_first = true;
        for line in lines.by_ref() {
            kept.push('\n');
            let text = line.trim();
            if is_first && (text.starts_with("#[") || text.starts_with("//")) {
                continue;
            }
            let ends = if is_first {
                text.ends_with([';', '}', ','])
            } else {
                indent(line) == outer && (text.starts_with('}') || text.ends_with(';'))
            };
            if ends {
                break;
            }
            is_first = false;
        }
    }
    kept
}

/// Returns the number of every line of `source` on which a literal color or size starts.
fn literals(source: &str) -> Vec<usize> {
    let code = without_tests(source);
    let mut found = Vec::new();
    for pattern in ["Color::from_hex", "Color::rgba", "Length::Fixed("] {
        for (at, _) in code.match_indices(pattern) {
            let rest = code[at + pattern.len()..].trim_start();
            // A width that is worked out is no literal one.
            let is_size = pattern.ends_with('(');
            if !is_size || rest.starts_with(|first: char| first.is_ascii_digit()) {
                found.push(code[..at].matches('\n').count() + 1);
            }
        }
    }
    found.sort_unstable();
    found
}

#[test]
fn app_sources_have_no_literal_looks_but_the_known_ones() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    let mut used = vec![false; EXCEPTIONS.len()];
    let mut wrong = Vec::new();

    for path in files {
        let source = fs::read_to_string(&path).expect("a source file");
        let name = path.strip_prefix(&root).expect("below src");
        let name = name.to_string_lossy().replace('\\', "/");
        let lines: Vec<&str> = source.lines().collect();
        for number in literals(&source) {
            let text = lines[number - 1].trim();
            let exception = EXCEPTIONS.iter().position(|exception| {
                exception.file == name && exception.line.is_none_or(|line| line == text)
            });
            match exception {
                Some(index) => used[index] = true,
                None => wrong.push(format!("src/{name}:{number}: {text}")),
            }
        }
    }

    assert!(
        wrong.is_empty(),
        "take a token of the theme:\n{}",
        wrong.join("\n")
    );
    for (exception, used) in EXCEPTIONS.iter().zip(used) {
        assert!(
            used,
            "no longer needed: {} ({})",
            exception.file, exception.reason
        );
    }
}

#[test]
fn literal_looks_are_found_outside_tests_and_comments() {
    let source = "\
fn page() {
    let a = Color::from_hex(1);
    let b = [1].map(Color::from_hex);
    let c = Color::rgba(0, 0, 0, 0);
    let d = Length::Fixed(200.0);
    let e = Length::Fixed(
        8.0,
    );
    let f = Length::Fixed(width);
    // Color::from_hex(2)
}

#[cfg(test)]
pub(crate) const fn only_for_tests(
    value: u32,
) -> Color {
    Color::from_hex(value)
}

#[cfg(test)]
mod flashes;

fn after() {
    Color::from_hex(3);
}

#[cfg(test)]
mod tests {
    const RED: Color = Color::from_hex(0xff_00_00);
}
";

    for source in [source.to_owned(), source.replace('\n', "\r\n")] {
        assert_eq!(literals(&source), [2, 3, 4, 5, 6, 24]);
    }
}
