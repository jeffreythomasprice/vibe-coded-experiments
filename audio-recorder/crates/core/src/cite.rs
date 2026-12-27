//! Models miscopy clock times, so they cite transcript lines as `[L<number>]` instead.

use std::{collections::BTreeSet, ops::Range};

use crate::transcript::format_timestamp;

const TIMELINE_HEADING: &str = "## Timeline";

/// A citation, or a clock time the model wrote itself (`line` is `None`).
struct Tag {
    span: Range<usize>,
    line: Option<usize>,
}

pub fn tag(line: usize) -> String {
    format!("[L{line}]")
}

pub fn cited(text: &str) -> BTreeSet<usize> {
    text.lines().flat_map(find).filter_map(|tag| tag.line).collect()
}

/// Rewrites citations of `known` lines as `[L<number>]` and removes all others, along with clock
/// times that start a list item. A range is cited by its first line.
pub fn retain(text: &str, known: &BTreeSet<usize>) -> String {
    let mut dropped = 0;
    let lines: Vec<String> = text
        .lines()
        .map(|line| {
            let mut out = line.to_string();
            for Tag { mut span, line: number } in find(line).into_iter().rev() {
                match number.filter(|number| known.contains(number)) {
                    Some(number) => out.replace_range(span, &tag(number)),
                    None => {
                        dropped += 1;
                        if line[..span.start].ends_with("**") && line[span.end..].starts_with("**") {
                            span = span.start - 2..span.end + 2;
                        }
                        if line[span.end..].starts_with(' ') && (span.start == 0 || line[..span.start].ends_with(' ')) {
                            span.end += 1;
                        }
                        out.replace_range(span, "");
                    }
                }
            }
            out
        })
        .collect();
    if dropped > 0 {
        tracing::warn!("removed {dropped} timestamps that do not refer to the material given to the model");
    }
    lines.join("\n")
}

/// Puts the timeline in order and replaces citations with the time their line starts.
/// `starts_ns[0]` belongs to line 1. Expects the output of [`retain`].
pub fn resolve(text: &str, starts_ns: &[u64]) -> String {
    let lines: Vec<String> = sort_timeline(text)
        .into_iter()
        .map(|line| {
            let mut out = line.to_string();
            for Tag { span, line: number } in find(line).into_iter().rev() {
                if let Some(start) = number.and_then(|n| n.checked_sub(1)).and_then(|i| starts_ns.get(i)) {
                    out.replace_range(span, &format!("[{}]", format_timestamp(*start)));
                }
            }
            out
        })
        .collect();
    lines.join("\n")
}

fn sort_timeline(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut items: Vec<(usize, Vec<&str>)> = Vec::new();
    let mut in_timeline = false;
    let mut blanks = 0;
    for line in text.lines() {
        if in_timeline && list_marker(line).is_some() && !line.starts_with(char::is_whitespace) {
            let previous = items.last().map_or(0, |item| item.0);
            let number = find(line).iter().find_map(|tag| tag.line);
            items.push((number.unwrap_or(previous), vec![line]));
            blanks = 0;
        } else if line.trim().is_empty() && !items.is_empty() {
            blanks += 1;
        } else if let Some(item) = items.last_mut().filter(|_| line.starts_with(char::is_whitespace)) {
            item.1.push(line);
            blanks = 0;
        } else {
            flush(&mut out, &mut items);
            out.extend(std::iter::repeat_n("", std::mem::take(&mut blanks)));
            if line.starts_with("# ") || line.starts_with("## ") {
                in_timeline = line.trim_end() == TIMELINE_HEADING;
            }
            out.push(line);
        }
    }
    flush(&mut out, &mut items);
    out
}

fn flush<'a>(out: &mut Vec<&'a str>, items: &mut Vec<(usize, Vec<&'a str>)>) {
    items.sort_by_key(|item| item.0);
    out.extend(items.drain(..).flat_map(|item| item.1));
}

/// The length of the indentation and bullet or number that open a list item.
fn list_marker(line: &str) -> Option<usize> {
    let body = line.trim_start();
    let digits = body.len() - body.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let marker = if digits > 0 && body[digits..].starts_with(['.', ')']) {
        digits + 1
    } else if body.starts_with(['-', '*', '+']) {
        1
    } else {
        return None;
    };
    let rest = &body[marker..];
    rest.starts_with(' ').then(|| line.len() - rest.trim_start().len())
}

fn find(line: &str) -> Vec<Tag> {
    let item_start = list_marker(line).unwrap_or(line.len() - line.trim_start().len());
    let text_start = line.len() - line[item_start..].trim_start_matches('*').len();
    let mut tags = Vec::new();
    let mut from = 0;
    while let Some(found) = line[from..].find(['[', '(']) {
        let open = from + found;
        let close = if line[open..].starts_with('[') { ']' } else { ')' };
        from = open + 1;
        let Some(length) = line[from..].find(['[', ']', '(', ')']) else { break };
        let end = from + length;
        if !line[end..].starts_with(close) {
            continue;
        }
        let inner = &line[from..end];
        let number = cited_line(inner);
        if number.is_some() || (open == text_start && close == ']' && is_clock(inner)) {
            tags.push(Tag { span: open..end + 1, line: number });
            from = end + 1;
        }
    }
    if let Some((length, number)) = bare_tag(&line[text_start..]) {
        tags.insert(0, Tag { span: text_start..text_start + length, line: Some(number) });
    }
    tags
}

/// The first line of `L12`, `L12-15`, `L12, L14` and the like.
fn cited_line(inner: &str) -> Option<usize> {
    let rest = inner.trim().strip_prefix('L')?;
    let is_list = rest.chars().all(|c| c.is_ascii_digit() || "L-–—, ".contains(c));
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if is_list { rest[..digits].parse().ok() } else { None }
}

fn bare_tag(text: &str) -> Option<(usize, usize)> {
    let is_part = |c: char| c.is_ascii_digit() || "L-–—".contains(c);
    let length = text.len() - text.trim_start_matches(is_part).len();
    let token = text[..length].trim_end_matches(['-', '–', '—']);
    if text[token.len()..].starts_with(char::is_alphanumeric) {
        return None;
    }
    cited_line(token).map(|number| (token.len(), number))
}

fn is_clock(inner: &str) -> bool {
    let parts: Vec<&str> = inner.split(':').collect();
    (2..=3).contains(&parts.len()) && parts.iter().all(|p| (1..=2).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> BTreeSet<usize> {
        [1, 2, 3, 12].into()
    }

    #[test]
    fn every_citation_form_is_normalized() {
        for form in ["[L12]", "[L12-15]", "[L12–L15]", "[L12, L14]", "(L12)"] {
            assert_eq!(retain(&format!("- {form} a"), &known()), "- [L12] a", "{form}");
        }
        assert_eq!(retain("**[L12]** a", &known()), "**[L12]** a");
        assert_eq!(retain("- L12: a", &known()), "- [L12]: a");
        assert_eq!(retain("4. L12-L14 a", &known()), "4. [L12] a");
        assert_eq!(retain("said so (L2).\n\n  - [L3] b", &known()), "said so [L2].\n\n  - [L3] b");
    }

    #[test]
    fn other_brackets_are_left_alone() {
        let text = "- [Speaker 1] the L1 cache (Level 34) [Lobby] at 10:45 [sic] (see [BW01 Mono])\n- L4D is a game";
        assert_eq!(retain(text, &known()), text);
    }

    #[test]
    fn unknown_lines_and_written_clock_times_are_removed() {
        assert_eq!(retain("- [L99] a", &known()), "- a");
        assert_eq!(retain("- **[L99]** a", &known()), "- a");
        assert_eq!(retain("- [10:45] a [L1]", &known()), "- a [L1]");
        assert_eq!(retain("- **[04:10:34]** a", &known()), "- a");
        assert_eq!(retain("they said (L99), then left", &known()), "they said , then left");
        assert_eq!(retain("- meet at [10:45]", &known()), "- meet at [10:45]");
    }

    #[test]
    fn cited_collects_line_numbers() {
        assert_eq!(cited("[L2] x\n- [L12-14] y\n[00:00:01] z"), [2, 12].into());
    }

    #[test]
    fn resolve_replaces_tags_with_times() {
        let starts = [0, 61_000_000_000, 3_723_000_000_000];
        assert_eq!(resolve("- [L3] a (b) [L1]\n- [L9] c", &starts), "- [01:02:03] a (b) [00:00:00]\n- [L9] c");
    }

    #[test]
    fn only_the_timeline_is_sorted() {
        let starts = [1, 2, 3].map(|s| s * 1_000_000_000);
        let text = "## Key points\n- [L3] z\n- [L1] a\n\n## Timeline\n- [L3] third\n\n- [L1] first\n  - detail\n- untimed\n- [L2] second\n\n## Other\n- [L2] y\n- [L1] x";
        let expected = "## Key points\n- [00:00:03] z\n- [00:00:01] a\n\n## Timeline\n- [00:00:01] first\n  - detail\n- untimed\n- [00:00:02] second\n- [00:00:03] third\n\n## Other\n- [00:00:02] y\n- [00:00:01] x";
        assert_eq!(resolve(text, &starts), expected);
    }
}
