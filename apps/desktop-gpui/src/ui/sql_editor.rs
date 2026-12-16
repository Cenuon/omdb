//! The SQL query editor: the library's code editor, configured for SQL.
//!
//! The editing engine, caret, selection, input method, undo history, line
//! numbers and completion popup belong to `gpui_kit`'s `Editor`. This module
//! only adds what a SQL console needs on top: the language, the app's shared
//! completion list, the query font, and the statement a run should execute.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use crate::sql_completion::SqlCompletionProvider;
use crate::*;
use gpui_kit::component::input::{CompletionProvider, EditorState, TabSize};

/// Create the state behind a query or DDL editor.
///
/// `suggestions` is the application's live completion list: keywords, tables
/// and the columns of the table in front, as `(text, detail)` pairs. Passing
/// `None` creates a read-only viewer with no completion provider.
pub(crate) fn new_state(
    sql: impl Into<SharedString>,
    placeholder: impl Into<SharedString>,
    suggestions: Option<Rc<RefCell<Vec<(String, String)>>>>,
    cursor_at_end: bool,
    window: &mut Window,
    cx: &mut App,
) -> Entity<EditorState> {
    let settings = crate::load_settings();
    let provider: Option<Rc<dyn CompletionProvider>> = if settings.editor_auto_complete {
        suggestions
            .map(|items| Rc::new(SqlCompletionProvider::new(items)) as Rc<dyn CompletionProvider>)
    } else {
        None
    };
    let line_numbers = settings.editor_line_numbers;
    let soft_wrap = settings.editor_soft_wrap;
    let tab_size = settings.editor_tab_size.clamp(2, 8);
    cx.new(move |cx| {
        let mut state = EditorState::new(window, cx)
            .language("sql")
            .line_number(line_numbers)
            .folding(false)
            .soft_wrap(soft_wrap)
            .tab_size(TabSize {
                tab_size,
                hard_tabs: false,
            })
            .placeholder(placeholder)
            .default_value(sql);
        state.lsp_mut().completion_provider = provider;
        // A prefilled query is meant to be run or continued, so start at its
        // end rather than before its first keyword.
        if cursor_at_end {
            let end = state.text().len();
            state.set_selected_range(end..end, cx);
        }
        state
    })
}

/// Create a read-only definition viewer for the table properties panel.
pub(crate) fn new_definition_state(
    text: impl Into<SharedString>,
    is_json: bool,
    window: &mut Window,
    cx: &mut App,
) -> Entity<EditorState> {
    let language = if is_json { "json" } else { "sql" };
    cx.new(move |cx| {
        EditorState::new(window, cx)
            .language(language)
            .line_number(true)
            .folding(false)
            .soft_wrap(false)
            .tab_size(TabSize {
                tab_size: 4,
                hard_tabs: false,
            })
            .placeholder("")
            .default_value(text)
    })
}

/// The tables named in the statement around the caret, for the completion
/// context. `FROM` and `JOIN` names only, matching the query runner.
pub(crate) fn tables_for_editor(editor: &Entity<EditorState>, cx: &App) -> Vec<String> {
    let state = editor.read(cx);
    let text = state.value();
    let statement = statement_at(text.as_str(), state.cursor());
    let tables = crate::sql_tables(&statement);
    if std::env::var_os("OMDB_KEY_TRACE").is_some() {
        eprintln!(
            "editor tables: cursor={} statement_len={} tables={tables:?}",
            state.cursor(),
            statement.len()
        );
    }
    tables
}

/// The SQL a run or an EXPLAIN should send: the selection when there is one,
/// otherwise either the whole buffer (`run_all`) or the statement holding the caret.
pub(crate) fn sql_for_run(editor: &Entity<EditorState>, run_all: bool, cx: &App) -> String {
    let state = editor.read(cx);
    let text = state.value();
    let selection = state.selected_range();
    if selection.start < selection.end {
        return text
            .get(selection)
            .unwrap_or_default()
            .trim()
            .to_string();
    }
    if run_all {
        return text.trim().to_string();
    }
    statement_at(text.as_str(), state.cursor())
}

/// Each semicolon-delimited statement, as a byte range. Semicolons inside
/// strings and comments do not split.
fn statement_ranges(text: &str) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let mut ranges = Vec::new();
    let mut start = None;
    let mut index = 0;
    let mut quote: Option<u8> = None;
    let mut line_comment = false;
    let mut block_comment = false;

    while index < bytes.len() {
        let byte = bytes[index];
        if line_comment {
            if byte == b'\n' {
                line_comment = false;
            }
            index += 1;
            continue;
        }
        if block_comment {
            if byte == b'*' && bytes.get(index + 1) == Some(&b'/') {
                block_comment = false;
                index += 2;
            } else {
                index += 1;
            }
            continue;
        }
        if let Some(delimiter) = quote {
            if byte == b'\\' {
                // A backslash escapes the next byte in MySQL strings.
                index = (index + 2).min(bytes.len());
                continue;
            }
            if byte == delimiter {
                if bytes.get(index + 1) == Some(&delimiter) {
                    // SQL doubles a delimiter to write it literally.
                    index += 2;
                    continue;
                }
                quote = None;
            }
            index += 1;
            continue;
        }
        if byte.is_ascii_whitespace() {
            index += 1;
            continue;
        }
        if start.is_none() {
            start = Some(index);
        }
        match byte {
            b'\'' | b'"' | b'`' => {
                quote = Some(byte);
                index += 1;
            }
            b'-' if bytes.get(index + 1) == Some(&b'-') => {
                line_comment = true;
                index += 2;
            }
            // MySQL's other line comment marker.
            b'#' => {
                line_comment = true;
                index += 1;
            }
            b'/' if bytes.get(index + 1) == Some(&b'*') => {
                block_comment = true;
                index += 2;
            }
            b';' => {
                if let Some(start) = start.take() {
                    ranges.push(start..index + 1);
                }
                index += 1;
            }
            _ => index += 1,
        }
    }
    if let Some(start) = start {
        ranges.push(start..bytes.len());
    }
    ranges
}

/// The statement under the caret. When the caret sits between statements, the
/// one just written wins; before the first statement, the first one answers.
fn statement_at(text: &str, cursor: usize) -> String {
    let cursor = cursor.min(text.len());
    let ranges = statement_ranges(text);
    let mut previous = None;
    for range in ranges {
        if cursor < range.start {
            let chosen = previous.clone().unwrap_or_else(|| range.clone());
            return text[chosen].trim().to_string();
        }
        if cursor <= range.end {
            return text[range].trim().to_string();
        }
        previous = Some(range);
    }
    previous
        .and_then(|range| text.get(range))
        .map(str::trim)
        .filter(|statement| !statement.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| text.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_uses_the_statement_the_caret_is_in() {
        let sql = "SELECT 1;\nSELECT 2;\nSELECT 3;";
        assert_eq!(statement_at(sql, 2), "SELECT 1;");
        assert_eq!(statement_at(sql, 14), "SELECT 2;");
        assert_eq!(statement_at(sql, sql.len()), "SELECT 3;");
    }

    #[test]
    fn a_semicolon_inside_a_string_does_not_split() {
        let sql = "SELECT ';' AS a; SELECT 2;";
        assert_eq!(statement_at(sql, 2), "SELECT ';' AS a;");
        assert_eq!(statement_at(sql, sql.len()), "SELECT 2;");
    }

    #[test]
    fn a_semicolon_inside_a_comment_does_not_split() {
        let sql = "SELECT 1 -- one; still one\n; SELECT 2;";
        assert_eq!(statement_at(sql, 2), "SELECT 1 -- one; still one\n;");
        assert_eq!(statement_at(sql, sql.len()), "SELECT 2;");
    }

    #[test]
    fn text_without_a_semicolon_is_one_statement() {
        assert_eq!(statement_at("  SELECT 1  ", 4), "SELECT 1");
    }

    #[test]
    fn whitespace_between_statements_keeps_the_previous_one() {
        let sql = "SELECT 1;\n\n   SELECT 2;";
        assert_eq!(statement_at(sql, 11), "SELECT 1;");
    }

    #[test]
    fn the_tables_of_the_statement_are_what_completion_must_fetch() {
        let sql = "select * from manuscript where article_no = 1";
        assert_eq!(
            crate::sql_tables(&statement_at(sql, sql.len())),
            ["manuscript"]
        );

        let sql = "select * from manuscript m join article a on a.id = m.article_id";
        assert_eq!(
            crate::sql_tables(&statement_at(sql, sql.len())),
            ["manuscript", "article"]
        );
    }
}
