//! SQL completion for the query editor.
//!
//! The editor's completion menu belongs to `gpui_kit`; this provider only
//! supplies candidates. The application owns the live list — keywords, every
//! table this session has listed, and the columns of the table in front — so a
//! table opened in another tab is offered here without either view knowing
//! about the other.

use std::cell::RefCell;
use std::rc::Rc;

use anyhow::Result;
use gpui_kit::component::input::{CompletionProvider, Rope, RopeExt};
use gpui_kit::{App, Task, Window};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit,
    CompletionTriggerKind, Range, TextEdit,
};

/// Common SQL functions. Keywords and schema names come from the application's
/// live list; these do not depend on the database in front.
const FUNCTIONS: &[&str] = &[
    "COUNT",
    "SUM",
    "AVG",
    "MIN",
    "MAX",
    "COALESCE",
    "IFNULL",
    "NULLIF",
    "NOW",
    "CURDATE",
    "CURTIME",
    "DATE_FORMAT",
    "DATEDIFF",
    "CONCAT",
    "CONCAT_WS",
    "SUBSTRING",
    "LENGTH",
    "TRIM",
    "UPPER",
    "LOWER",
    "ROUND",
    "FLOOR",
    "CEIL",
    "CAST",
    "GROUP_CONCAT",
    "ROW_NUMBER",
    "RANK",
    "DENSE_RANK",
];

pub(crate) struct SqlCompletionProvider {
    items: Rc<RefCell<Vec<(String, String)>>>,
}

impl SqlCompletionProvider {
    pub(crate) fn new(items: Rc<RefCell<Vec<(String, String)>>>) -> Self {
        Self { items }
    }
}

/// The identifier ending at `offset`, which the menu uses as its query.
fn word_prefix(rope: &Rope, offset: usize) -> String {
    let before = rope.slice(..offset).to_string();
    let prefix: Vec<char> = before
        .chars()
        .rev()
        .take_while(|ch| ch.is_alphanumeric() || *ch == '_')
        .collect();
    prefix.into_iter().rev().collect()
}

fn kind_of(detail: &str) -> CompletionItemKind {
    match detail.to_ascii_lowercase().as_str() {
        "keyword" => CompletionItemKind::KEYWORD,
        "function" => CompletionItemKind::FUNCTION,
        "table" => CompletionItemKind::STRUCT,
        _ => CompletionItemKind::FIELD,
    }
}

fn item(
    label: &str,
    detail: &str,
    kind: CompletionItemKind,
    range: Range,
    prefix: &str,
) -> CompletionItem {
    CompletionItem {
        label: label.to_string(),
        detail: (!detail.is_empty()).then(|| detail.to_string()),
        filter_text: Some(prefix.to_string()),
        kind: Some(kind),
        text_edit: Some(CompletionTextEdit::Edit(TextEdit {
            range,
            new_text: label.to_string(),
        })),
        ..Default::default()
    }
}

/// Prefix matches first — keywords, functions, tables and columns together —
/// then tables and columns found inside the word. Labels are unique
/// case-insensitively, and the word already typed in full is not offered again.
fn ranked(
    candidates: Vec<(String, String, CompletionItemKind)>,
    needle: &str,
) -> Vec<(String, String, CompletionItemKind)> {
    let mut starts = Vec::new();
    let mut inside = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for candidate in candidates {
        let lower = candidate.0.to_ascii_lowercase();
        if !seen.insert(lower.clone()) {
            continue;
        }
        if !needle.is_empty() && lower == needle {
            continue;
        }
        if lower.starts_with(needle) {
            starts.push(candidate);
        } else if matches!(
            candidate.2,
            CompletionItemKind::STRUCT | CompletionItemKind::FIELD
        ) && lower.contains(needle)
        {
            // Schema names can be found by any part of their name; a keyword
            // found by a substring would only be noise.
            inside.push(candidate);
        }
    }
    let by_label = |left: &(String, String, CompletionItemKind),
                    right: &(String, String, CompletionItemKind)| {
        left.0
            .to_ascii_lowercase()
            .cmp(&right.0.to_ascii_lowercase())
    };
    starts.sort_by(by_label);
    inside.sort_by(by_label);
    starts.extend(inside);
    starts.truncate(80);
    starts
}

impl CompletionProvider for SqlCompletionProvider {
    fn completions(
        &self,
        rope: &Rope,
        offset: usize,
        trigger: CompletionContext,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Task<Result<CompletionResponse>> {
        let prefix = word_prefix(rope, offset);
        let invoked = trigger.trigger_kind == CompletionTriggerKind::INVOKED;
        if prefix.is_empty() && !invoked {
            return Task::ready(Ok(CompletionResponse::Array(Vec::new())));
        }
        let start = offset.saturating_sub(prefix.len());
        let range = Range::new(
            rope.offset_to_position(start),
            rope.offset_to_position(offset),
        );

        let mut candidates: Vec<(String, String, CompletionItemKind)> = FUNCTIONS
            .iter()
            .map(|name| {
                (
                    name.to_string(),
                    "function".to_string(),
                    CompletionItemKind::FUNCTION,
                )
            })
            .collect();
        for (text, detail) in self.items.borrow().iter() {
            candidates.push((text.clone(), detail.clone(), kind_of(detail)));
        }

        let needle = prefix.to_ascii_lowercase();
        let items = ranked(candidates, &needle)
            .into_iter()
            .map(|(label, detail, kind)| item(&label, &detail, kind, range, &prefix))
            .collect();
        Task::ready(Ok(CompletionResponse::Array(items)))
    }

    fn is_completion_trigger(&self, _offset: usize, new_text: &str, _cx: &mut App) -> bool {
        new_text
            .chars()
            .last()
            .is_some_and(|ch| ch.is_alphanumeric() || ch == '_')
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_read_backwards_to_the_identifier_boundary() {
        let rope = Rope::from("SELECT * FROM man");
        assert_eq!(word_prefix(&rope, rope.len()), "man");
        assert_eq!(word_prefix(&rope, 6), "SELECT");
        assert_eq!(word_prefix(&rope, 8), "");
    }

    #[test]
    fn a_table_becomes_a_struct_and_a_column_a_field() {
        assert_eq!(kind_of("table"), CompletionItemKind::STRUCT);
        assert_eq!(kind_of("keyword"), CompletionItemKind::KEYWORD);
        assert_eq!(kind_of("VARCHAR"), CompletionItemKind::FIELD);
        assert_eq!(kind_of(""), CompletionItemKind::FIELD);
    }

    #[test]
    fn candidates_are_deduplicated_case_insensitively() {
        let candidates = vec![
            (
                "users".to_string(),
                "table".to_string(),
                CompletionItemKind::STRUCT,
            ),
            (
                "USERS".to_string(),
                "table".to_string(),
                CompletionItemKind::STRUCT,
            ),
        ];
        let ranked = ranked(candidates, "u");
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].0, "users");
    }

    #[test]
    fn prefix_matches_come_before_substring_matches() {
        let candidates = vec![
            (
                "user_id".to_string(),
                "BIGINT".to_string(),
                CompletionItemKind::FIELD,
            ),
            (
                "users".to_string(),
                "table".to_string(),
                CompletionItemKind::STRUCT,
            ),
            (
                "created_user".to_string(),
                "BIGINT".to_string(),
                CompletionItemKind::FIELD,
            ),
        ];
        let ranked = ranked(candidates, "user");
        let labels: Vec<&str> = ranked.iter().map(|item| item.0.as_str()).collect();
        assert_eq!(labels, ["user_id", "users", "created_user"]);
    }

    #[test]
    fn a_keyword_is_not_offered_for_its_middle() {
        let candidates = vec![
            (
                "OFFSET".to_string(),
                "keyword".to_string(),
                CompletionItemKind::KEYWORD,
            ),
            (
                "offset_log".to_string(),
                "table".to_string(),
                CompletionItemKind::STRUCT,
            ),
        ];
        let ranked = ranked(candidates, "set");
        let labels: Vec<&str> = ranked.iter().map(|item| item.0.as_str()).collect();
        assert_eq!(labels, ["offset_log"]);
    }
}
