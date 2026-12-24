//! Every relative link in the repository's Markdown files must work.
//!
//! The test walks the repository (hidden folders and `target` are skipped,
//! so it also runs in the copy `scripts/check.sh` makes without `.git`),
//! reads every `*.md` file and checks each inline `[text](target)` link and
//! each reference definition `[label]: target` outside code: a file target
//! must exist, and a `#anchor` must match a heading of the target file
//! (GitHub's rule for anchor names).
//!
//! Not checked: Markdown files in hidden folders (`.github`, `.claude`,
//! ...), web links (`https://`, `mailto:`, [`WEB_PATHS`]), links inside code
//! spans or fenced blocks (fenced with ```` ``` ```` or `~~~`), and links
//! written as raw HTML.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Links that point at GitHub's web pages, not at files of the repository.
const WEB_PATHS: &[&str] = &["../../releases"];

/// Returns the repository root (two folders above this crate).
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Collects every Markdown file below `dir`, skipping hidden folders and `target`.
fn markdown_files(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if !name.starts_with('.') && name != "target" {
                markdown_files(&path, found);
            }
        } else if path.extension().is_some_and(|ext| ext == "md") {
            found.push(path);
        }
    }
}

/// Returns the lines of a Markdown text that are outside fenced code blocks
/// (fenced with ```` ``` ```` or `~~~`; a block ends at the kind of fence
/// that opened it).
fn prose_lines(text: &str) -> Vec<&str> {
    let mut fence: Option<&str> = None;
    let mut lines = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        let marker = ["```", "~~~"]
            .into_iter()
            .find(|marker| trimmed.starts_with(marker));
        match (fence, marker) {
            (None, Some(marker)) => fence = Some(marker),
            (Some(open), Some(marker)) if open == marker => fence = None,
            (None, None) => lines.push(line),
            _ => {}
        }
    }
    lines
}

/// Returns the anchor names GitHub gives to the headings of a Markdown text.
fn anchors(text: &str) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut names = Vec::new();
    for line in prose_lines(text) {
        let Some(title) = line.strip_prefix('#') else {
            continue;
        };
        let title = title.trim_start_matches('#').trim();
        let slug: String = title
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
            .map(|c| if c == ' ' { '-' } else { c })
            .collect();
        let count = seen.entry(slug.clone()).or_insert(0);
        names.push(if *count == 0 {
            slug
        } else {
            format!("{slug}-{count}")
        });
        *count += 1;
    }
    names
}

/// Returns the targets of the inline links and of the reference definition
/// (`[label]: target`) of one line, code spans removed. The text of a
/// footnote definition (`[^label]: text`) is not a target.
fn link_targets(line: &str) -> Vec<String> {
    let mut plain = String::new();
    for (index, part) in line.split('`').enumerate() {
        if index % 2 == 0 {
            plain.push_str(part);
        }
    }
    let mut targets = Vec::new();
    let definition = plain
        .trim_start()
        .strip_prefix('[')
        .filter(|rest| !rest.starts_with('^'))
        .and_then(|rest| rest.split_once("]:"));
    if let Some((_, target)) = definition {
        let target = target.split_whitespace().next().unwrap_or("");
        targets.push(target.trim_matches(['<', '>']).to_owned());
    }
    let mut rest = plain.as_str();
    while let Some(start) = rest.find("](") {
        rest = &rest[start + 2..];
        if let Some(end) = rest.find(')') {
            let target = rest[..end].split_whitespace().next().unwrap_or("");
            targets.push(target.trim_matches(['<', '>']).to_owned());
        }
    }
    targets
}

/// Returns one message per broken link of the Markdown file `path` (whose
/// text is `text`); `root` is only used to print short paths.
fn broken_links(root: &Path, path: &Path, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let shown = path.strip_prefix(root).unwrap_or(path).display();
    for line in prose_lines(text) {
        for target in link_targets(line) {
            if target.is_empty()
                || target.contains("://")
                || target.starts_with("mailto:")
                || WEB_PATHS.contains(&target.as_str())
            {
                continue;
            }
            let (file, anchor) = target.split_once('#').unwrap_or((&target, ""));
            let destination = if file.is_empty() {
                path.to_path_buf()
            } else {
                path.parent().unwrap_or(root).join(file)
            };
            if !destination.exists() {
                problems.push(format!("{shown}: `{target}`: no such file"));
            } else if !anchor.is_empty() {
                let known = fs::read_to_string(&destination).map(|body| anchors(&body));
                if !known.is_ok_and(|names| names.iter().any(|name| name == anchor)) {
                    problems.push(format!("{shown}: `{target}`: no such heading"));
                }
            }
        }
    }
    problems
}

#[test]
fn every_relative_link_in_the_markdown_files_works() {
    let root = repo_root();
    let mut files = Vec::new();
    markdown_files(&root, &mut files);
    assert!(files.len() > 5, "found only {} Markdown files", files.len());

    let mut problems = Vec::new();
    for file in &files {
        let text = fs::read_to_string(file).unwrap();
        problems.extend(broken_links(&root, file, &text));
    }

    assert!(
        problems.is_empty(),
        "broken links:\n{}",
        problems.join("\n")
    );
}

#[test]
fn a_link_to_a_missing_file_or_heading_is_reported() {
    let root = repo_root();
    let here = root.join("README.md");
    let text = "[a](NO_SUCH_FILE.md) [b](CONTRIBUTING.md#no-such-heading) [c](CONTRIBUTING.md#guardrails)\n\
                `[d](ALSO_MISSING.md)`\n\
                [e]: REFERENCE_MISSING.md\n\
                [f]: <CONTRIBUTING.md#guardrails>\n\
                ~~~\n[g](IN_TILDE_FENCE.md)\n```\n[h](STILL_IN_FENCE.md)\n~~~\n";

    let problems = broken_links(&root, &here, text);

    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(problems[2].contains("REFERENCE_MISSING.md"), "{problems:?}");
}

#[test]
fn a_footnote_definition_is_not_a_link() {
    let root = repo_root();
    let here = root.join("README.md");
    let text = "[^1]: Measured on Windows 11.\n[^note]: See [a](NO_SUCH_FILE.md).\n";

    let problems = broken_links(&root, &here, text);

    assert_eq!(problems, ["README.md: `NO_SUCH_FILE.md`: no such file"]);
}

#[test]
fn anchors_follow_the_github_rule() {
    let text =
        "# Adding a device\n## 4. Capture `x`\n```\n# not a heading\n```\n## Same\n## Same\n";

    assert_eq!(
        anchors(text),
        ["adding-a-device", "4-capture-x", "same", "same-1"]
    );
}
