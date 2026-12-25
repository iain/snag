use std::collections::BTreeMap;
use std::path::Path;

use anstyle::{AnsiColor, Style};
use textwrap::{Options, WordSplitter};

use crate::entry::{Entry, Status};

/// In a very narrow terminal it's better to let the terminal break lines.
const MINIMAL_ROOM: usize = 10;

const PLAIN: Style = Style::new();
const BOLD: Style = Style::new().bold();
const DIMMED: Style = Style::new().dimmed();
const REPO: Style = Style::new().bold().underline();
const NUMBER: Style = AnsiColor::Cyan.on_default();

/// The list of one of several repos, below its name.
pub fn repo(name: &str, entries: &[Entry], width: Option<usize>) -> String {
    let indent = "  ";
    let width = width.map(|width| width.saturating_sub(indent.len()));
    let topics = textwrap::indent(&topics(entries, width), indent);
    format!("{}\n{topics}", paint(REPO, name))
}

/// The list by topic. Only entries that aren't open say what their status is.
/// Lines longer than the width go on below their start.
pub fn topics(entries: &[Entry], width: Option<usize>) -> String {
    let id_width = entries
        .iter()
        .map(|entry| entry.id.to_string().len())
        .max()
        .unwrap_or(0);
    let mut topics: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for entry in entries {
        topics
            .entry(&entry.topic)
            .or_default()
            .push(in_list(entry, id_width, width));
    }
    let topics: Vec<String> = topics
        .into_iter()
        .map(|(topic, entries)| {
            let topic = paint_lines(BOLD, topic, 0, width);
            format!("{topic}\n{}", entries.join("\n"))
        })
        .collect();
    topics.join("\n\n")
}

fn in_list(entry: &Entry, id_width: usize, width: Option<usize>) -> String {
    let (number_style, title_style) = if is_shelved(&entry.status) {
        (DIMMED, DIMMED)
    } else {
        (NUMBER, PLAIN)
    };
    let id = format!("{:>id_width$}", entry.id);
    let indent = id_width + 4;
    let title = format!(
        "  {}  {}",
        paint(number_style, &id),
        paint_lines(title_style, &entry.title, indent, width)
    );
    if entry.status == Status::Open {
        title
    } else {
        let status = paint_lines(
            status_style(&entry.status),
            &entry.status.to_string(),
            indent,
            width,
        );
        format!("{title}\n{}{status}", " ".repeat(indent))
    }
}

fn status_style(status: &Status) -> Style {
    match status {
        Status::Open => PLAIN,
        Status::Waiting { .. } => AnsiColor::Yellow.on_default(),
        Status::InProgress { .. } => AnsiColor::Blue.on_default(),
        Status::InReview { .. } => AnsiColor::Green.on_default(),
        Status::Parked { .. } | Status::Rejected { .. } => DIMMED,
    }
}

/// Nothing happens to it until somebody changes their mind.
fn is_shelved(status: &Status) -> bool {
    matches!(status, Status::Parked { .. } | Status::Rejected { .. })
}

/// For text that starts after an indent, which its next lines get too.
fn paint_lines(style: Style, text: &str, indent: usize, width: Option<usize>) -> String {
    let lines = if let Some(width) = width {
        let room = width.saturating_sub(indent).max(MINIMAL_ROOM);
        // So a branch name stays in one piece, also when it's too long.
        let options = Options::new(room)
            .word_splitter(WordSplitter::NoHyphenation)
            .break_words(false);
        textwrap::wrap(text, options)
    } else {
        vec![text.into()]
    };
    let lines: Vec<String> = lines.iter().map(|line| paint(style, line)).collect();
    lines.join(&format!("\n{}", " ".repeat(indent)))
}

fn paint(style: Style, text: &str) -> String {
    format!("{style}{text}{style:#}")
}

/// Everything about one entry.
pub fn details(entry: &Entry, path: &Path) -> String {
    let id = paint(NUMBER, &entry.id.to_string());
    let mut lines = vec![
        format!("{id}  {}", paint(BOLD, &entry.title)),
        field("topic", &entry.topic),
        field(
            "status",
            &paint(status_style(&entry.status), &entry.status.to_string()),
        ),
    ];
    if !entry.files.is_empty() {
        lines.push(field("files", &entry.files.join(", ")));
    }
    if let Some(found) = &entry.found {
        lines.push(field("found", found));
    }
    lines.push(field("path", &path.display().to_string()));
    if !entry.body.is_empty() {
        lines.push(format!("\n{}", entry.body));
    }
    lines.join("\n")
}

fn field(name: &str, value: &str) -> String {
    format!("{} {value}", paint(DIMMED, &format!("{name}:")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_go_on_below_their_start() {
        let text = "+++\ntitle = 'Tabs forget their order'\ntopic = 'tab bar'\nstatus = 'parked'\nreason = 'nobody drags them'\n+++";
        let entry = Entry::parse(1, text).unwrap();

        let list = topics(&[entry], Some(20));

        let list = anstream::adapter::strip_str(&list).to_string();
        assert_eq!(
            list,
            "\
tab bar
  1  Tabs forget
     their order
     parked: nobody
     drags them"
        );
    }

    #[test]
    fn a_branch_name_is_not_broken_at_a_hyphen() {
        let text = "+++\ntitle = 'Tabs'\ntopic = 'tab bar'\nstatus = 'waiting'\nwaiting-for = 'the branch fix/tab-order'\n+++";
        let entry = Entry::parse(1, text).unwrap();

        let list = topics(&[entry], Some(24));

        let list = anstream::adapter::strip_str(&list).to_string();
        assert!(list.contains("fix/tab-order"), "{list}");

        let entry = Entry::parse(1, text).unwrap();
        let too_narrow = topics(&[entry], Some(16));
        let too_narrow = anstream::adapter::strip_str(&too_narrow).to_string();
        assert!(too_narrow.contains("fix/tab-order"), "{too_narrow}");
    }
}
