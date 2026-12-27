use std::{borrow::Cow, ops::Range};

use regex::Regex;
use serde::{Deserialize, Serialize};
use syntect::parsing::{ParseState, Scope, ScopeStack};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Importance {
    pub comments: bool,
    pub pattern: String,
    pub hide: bool,
    #[serde(skip)]
    pub format_patterns: [Vec<String>; 2],
    pub ignored_elements: std::collections::BTreeSet<String>,
}

pub(super) struct Line<'a> {
    pub comparison: Cow<'a, str>,
    source_len: usize,
    omitted: Vec<Range<usize>>,
}

impl<'a> Line<'a> {
    fn new(source: &'a str, mut omitted: Vec<Range<usize>>) -> Self {
        let comparison = if omitted.is_empty() {
            Cow::Borrowed(source)
        } else {
            omitted.sort_unstable_by_key(|r| r.start);
            let mut union: Vec<Range<usize>> = Vec::new();
            for range in omitted {
                match union.last_mut() {
                    Some(last) if last.end >= range.start => last.end = last.end.max(range.end),
                    _ => union.push(range),
                }
            }
            omitted = union;
            let mut value = String::new();
            let mut end = 0;
            for range in &omitted {
                value.push_str(&source[end..range.start]);
                end = range.end;
            }
            value.push_str(&source[end..]);
            Cow::Owned(value)
        };
        Self {
            comparison,
            source_len: source.len(),
            omitted,
        }
    }

    pub fn ignored_ranges(&self) -> &[Range<usize>] {
        &self.omitted
    }

    pub fn source_ranges(&self, range: Range<usize>) -> impl Iterator<Item = Range<usize>> + '_ {
        let mut source = 0;
        let mut comparison = 0;
        self.omitted
            .iter()
            .cloned()
            .chain(std::iter::once(self.source_len..self.source_len))
            .map(move |omitted| {
                let segment = (source, comparison..comparison + (omitted.start - source));
                comparison = segment.1.end;
                source = omitted.end;
                segment
            })
            .take_while(move |(_, segment)| segment.start < range.end)
            .filter_map(move |(source, segment)| {
                let start = range.start.max(segment.start);
                let end = range.end.min(segment.end);
                (start < end)
                    .then(|| source + (start - segment.start)..source + (end - segment.start))
            })
    }
}

pub(super) fn project<'a>(
    lines: &[&'a str],
    path: &str,
    comments: bool,
    patterns: &[Regex],
) -> Vec<Line<'a>> {
    let mut parser = comments
        .then(|| crate::highlight::syntax_for(path))
        .flatten()
        .map(ParseState::new);
    let mut scopes = ScopeStack::new();
    let comment = Scope::new("comment").expect("valid comment scope");
    let in_comment =
        |scopes: &ScopeStack| scopes.as_slice().iter().any(|&s| comment.is_prefix_of(s));
    lines
        .iter()
        .map(|raw| {
            let source = raw.strip_suffix('\n').unwrap_or(raw);
            let text = source.strip_suffix('\r').unwrap_or(source);
            let mut ignored = Vec::new();
            if let Some(state) = parser.as_mut() {
                let parsed = (|| {
                    let mut start = 0;
                    for (offset, op) in state.parse_line(raw, crate::highlight::syntaxes()).ok()? {
                        let end = offset.min(text.len());
                        if start < end && in_comment(&scopes) {
                            ignored.push(start..end);
                        }
                        scopes.apply(&op).ok()?;
                        start = end;
                    }
                    if start < text.len() && in_comment(&scopes) {
                        ignored.push(start..text.len());
                    }
                    Some(())
                })();
                if parsed.is_none() {
                    ignored.clear();
                    parser = None;
                }
            }
            if let Some(last) = ignored.last().filter(|r| r.end == text.len()) {
                // Whitespace separating a trailing comment from code belongs to the comment.
                let start = ignored.iter().rev().skip(1).fold(last.start, |start, r| {
                    if r.end == start {
                        r.start
                    } else {
                        start
                    }
                });
                let trimmed = text[..start].trim_end().len();
                if trimmed < start {
                    ignored.push(trimmed..start);
                }
            }
            for pattern in patterns {
                ignored.extend(
                    pattern
                        .find_iter(text)
                        .filter(|m| !m.is_empty())
                        .map(|m| m.range()),
                );
            }
            Line::new(source, ignored)
        })
        .collect()
}
