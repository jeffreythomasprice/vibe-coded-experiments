use std::ops::Range;

use crate::llm::{estimate_tokens, quarter_tokens};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    /// The lines this chunk is responsible for; the bodies of all chunks partition the input.
    pub body: Range<usize>,
    /// Read-only text preceding the body, shared with the previous chunk.
    pub before: String,
    pub after: String,
}

fn cost(line: &str) -> u32 {
    estimate_tokens(line).saturating_add(1)
}

pub fn total_cost(lines: &[String]) -> u32 {
    lines.iter().fold(0u32, |sum, line| sum.saturating_add(cost(line)))
}

/// Breaks lines costing more than `max` tokens, between words where possible.
pub fn wrap(lines: &[String], max: u32) -> Vec<String> {
    let mut out = Vec::new();
    for line in lines {
        let mut rest = line.as_str();
        while cost(rest) > max {
            let (head, tail) = rest.split_at(cut_point(rest, max));
            out.push(head.trim_end().to_string());
            rest = tail.trim_start();
        }
        if !rest.is_empty() {
            out.push(rest.to_string());
        }
    }
    out
}

fn cut_point(text: &str, max: u32) -> usize {
    let limit = u64::from(max.saturating_sub(1)) * 4;
    let mut used = 0;
    let mut word_end = None;
    for (index, c) in text.char_indices() {
        used += quarter_tokens(c);
        if index > 0 && c.is_whitespace() {
            word_end = Some(index);
        }
        if index > 0 && used > limit {
            return word_end.unwrap_or(index);
        }
    }
    text.len()
}

/// Splits lines into chunks whose body and context together fit in `budget` tokens, with up to
/// `overlap` tokens of context on each side. A line over budget gets a chunk of its own.
pub fn split(lines: &[String], budget: u32, overlap: u32) -> Vec<Chunk> {
    if lines.is_empty() {
        return Vec::new();
    }
    if total_cost(lines) <= budget {
        return vec![Chunk { body: 0..lines.len(), before: String::new(), after: String::new() }];
    }
    let allowance = overlap.min(budget / 4);
    let body_budget = budget - 2 * allowance;
    let mut bodies = Vec::new();
    let mut start = 0;
    let mut used = 0u32;
    for (index, line) in lines.iter().enumerate() {
        if index > start && used.saturating_add(cost(line)) > body_budget {
            bodies.push(start..index);
            start = index;
            used = 0;
        }
        used = used.saturating_add(cost(line));
    }
    bodies.push(start..lines.len());

    bodies
        .into_iter()
        .map(|body| {
            let oversized = body.len() == 1 && cost(&lines[body.start]) > body_budget;
            let allowance = if oversized { 0 } else { allowance };
            let before = context(lines[..body.start].iter().rev(), allowance, Side::Before);
            let after = context(lines[body.end..].iter(), allowance, Side::After);
            Chunk { body, before, after }
        })
        .collect()
}

#[derive(Clone, Copy)]
enum Side {
    Before,
    After,
}

fn context<'a>(nearest_first: impl Iterator<Item = &'a String>, allowance: u32, side: Side) -> String {
    let mut picked = Vec::new();
    let mut used = 0u32;
    for line in nearest_first {
        used = used.saturating_add(cost(line));
        if used > allowance {
            if picked.is_empty() {
                let part = partial(line, allowance, side);
                if !part.is_empty() {
                    picked.push(part);
                }
            }
            break;
        }
        picked.push(line.clone());
    }
    if matches!(side, Side::Before) {
        picked.reverse();
    }
    picked.join("\n")
}

fn partial(line: &str, allowance: u32, side: Side) -> String {
    let mut words: Vec<&str> = line.split_whitespace().collect();
    if matches!(side, Side::Before) {
        words.reverse();
    }
    let mut used = 1u32;
    let mut picked: Vec<&str> = words
        .into_iter()
        .take_while(|word| {
            used = used.saturating_add(estimate_tokens(word).max(1));
            used <= allowance
        })
        .collect();
    if matches!(side, Side::Before) {
        picked.reverse();
    }
    picked.join(" ")
}

pub fn render(chunk: &Chunk, lines: &[String], tag: &str) -> String {
    let mut out = String::new();
    let mut block = |tag: &str, text: &str| {
        if !text.is_empty() {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(&format!("<{tag}>\n{}\n</{tag}>", text.trim_end()));
        }
    };
    block("context_before", &chunk.before);
    block(tag, &lines[chunk.body.clone()].join("\n"));
    block("context_after", &chunk.after);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("[00:00:{i:02}] spoken line number {i}")).collect()
    }

    fn total(chunk: &Chunk, lines: &[String]) -> u32 {
        let context = chunk.before.lines().chain(chunk.after.lines()).map(cost).sum::<u32>();
        lines[chunk.body.clone()].iter().map(|l| cost(l)).sum::<u32>() + context
    }

    #[test]
    fn everything_that_fits_is_one_chunk() {
        assert!(split(&[], 100, 10).is_empty());
        let input = lines(3);
        assert_eq!(split(&input, 1000, 100), [Chunk { body: 0..3, before: String::new(), after: String::new() }]);
    }

    #[test]
    fn bodies_partition_lines_and_context_overlaps_within_budget() {
        let input = lines(100);
        let chunks = split(&input, 100, 20);
        assert!(chunks.len() > 2);
        let mut next = 0;
        for (index, chunk) in chunks.iter().enumerate() {
            assert_eq!(chunk.body.start, next);
            next = chunk.body.end;
            assert!(total(chunk, &input) <= 100);
            assert_eq!(chunk.before.is_empty(), index == 0);
            assert_eq!(chunk.after.is_empty(), index == chunks.len() - 1);
            if index > 0 {
                assert!(chunk.before.ends_with(&input[chunk.body.start - 1]));
            }
            if index + 1 < chunks.len() {
                assert!(chunk.after.starts_with(&input[chunk.body.end]));
            }
        }
        assert_eq!(next, input.len());
    }

    #[test]
    fn long_neighbours_are_cut_at_word_boundaries() {
        let long = "alpha bravo charlie delta echo foxtrot golf hotel india juliett kilo lima".repeat(2);
        let input = vec![long.clone(), "short one".to_string(), long.clone()];
        let chunks = split(&input, 50, 8);
        let middle = chunks.iter().find(|c| c.body == (1..2)).unwrap();
        assert!(!middle.before.is_empty() && long.ends_with(&format!(" {}", middle.before)));
        assert!(!middle.after.is_empty() && long.starts_with(&format!("{} ", middle.after)));
    }

    #[test]
    fn an_oversized_line_stands_alone() {
        let input = vec!["a".to_string(), "word ".repeat(100), "b".to_string()];
        let chunks = split(&input, 40, 8);
        let big = chunks.iter().find(|c| c.body == (1..2)).unwrap();
        assert!(big.before.is_empty() && big.after.is_empty());
        assert_eq!(chunks.len(), 3);
    }

    #[test]
    fn wrap_breaks_long_lines_without_losing_text() {
        let input = vec!["short".to_string(), "alpha bravo charlie delta ".repeat(20), "x".repeat(200)];
        let wrapped = wrap(&input, 16);
        assert!(wrapped.iter().all(|line| cost(line) <= 16), "{wrapped:?}");
        assert_eq!(wrapped[0], "short");
        let letters = |lines: &[String]| lines.concat().replace(' ', "");
        assert_eq!(letters(&wrapped), letters(&input));
        assert!(wrapped[1].ends_with("alpha") || wrapped[1].ends_with("bravo") || wrapped[1].ends_with("charlie") || wrapped[1].ends_with("delta"));
    }

    #[test]
    fn render_tags_context_separately() {
        let input = lines(3);
        let chunk = Chunk { body: 1..2, before: input[0].clone(), after: String::new() };
        let text = render(&chunk, &input, "transcript");
        assert_eq!(text, format!("<context_before>\n{}\n</context_before>\n\n<transcript>\n{}\n</transcript>", input[0], input[1]));
    }
}
