use serde::{Deserialize, Serialize};
use similar::{DiffOp, TextDiff};

pub const MAX_DIFF_BYTES: usize = 1_000_000;
pub const MAX_DIFF_CHANGES: usize = 1_000;
pub const MAX_LARGE_DIFF_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_LARGE_DIFF_CHANGES: usize = 10_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TextChange {
    pub id: usize,
    pub old_start: usize,
    pub old_end: usize,
    pub old_text: String,
    pub new_text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffError {
    pub code: &'static str,
}

impl std::fmt::Display for DiffError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.code)
    }
}

impl std::error::Error for DiffError {}

fn error(code: &'static str) -> DiffError {
    DiffError { code }
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn line_starts(lines: &[&str]) -> Vec<usize> {
    let mut starts = Vec::with_capacity(lines.len() + 1);
    let mut offset = 0;
    starts.push(0);
    for line in lines {
        offset += utf16_len(line);
        starts.push(offset);
    }
    starts
}

/// Produces line-oriented changes with UTF-16 offsets suitable for CodeMirror.
pub fn line_changes(original: &str, revised: &str) -> Result<Vec<TextChange>, DiffError> {
    line_changes_with_limits(original, revised, MAX_DIFF_BYTES, MAX_DIFF_CHANGES)
}

/// History diff with a larger budget; AI selection/editor diff uses the small one.
pub fn large_line_changes(original: &str, revised: &str) -> Result<Vec<TextChange>, DiffError> {
    line_changes_with_limits(
        original,
        revised,
        MAX_LARGE_DIFF_BYTES,
        MAX_LARGE_DIFF_CHANGES,
    )
}

fn line_changes_with_limits(
    original: &str,
    revised: &str,
    max_bytes: usize,
    max_changes: usize,
) -> Result<Vec<TextChange>, DiffError> {
    if original.len() > max_bytes || revised.len() > max_bytes {
        return Err(error("diff_too_large"));
    }
    let old_lines = original.split_inclusive('\n').collect::<Vec<_>>();
    let new_lines = revised.split_inclusive('\n').collect::<Vec<_>>();
    let old_starts = line_starts(&old_lines);
    let diff = TextDiff::from_lines(original, revised);
    let mut changes = Vec::new();
    for operation in diff.ops() {
        match operation {
            DiffOp::Equal { .. } => continue,
            DiffOp::Delete { .. } | DiffOp::Insert { .. } | DiffOp::Replace { .. } => {}
        }
        let old_range = operation.old_range();
        let new_range = operation.new_range();
        let old_text = old_lines[old_range.clone()].concat();
        let new_text = new_lines[new_range.clone()].concat();
        if old_text == new_text {
            continue;
        }
        if changes.len() >= max_changes {
            return Err(error("diff_too_many_changes"));
        }
        changes.push(TextChange {
            id: changes.len(),
            old_start: old_starts[old_range.start],
            old_end: old_starts[old_range.end],
            old_text,
            new_text,
        });
    }
    Ok(changes)
}

fn byte_index(text: &str, utf16_offset: usize) -> Option<usize> {
    let mut offset = 0;
    for (index, character) in text.char_indices() {
        if offset == utf16_offset {
            return Some(index);
        }
        if offset > utf16_offset {
            return None;
        }
        offset += character.len_utf16();
    }
    (offset == utf16_offset).then_some(text.len())
}

/// Applies all changes to the original text. Changes must not overlap.
pub fn apply_all(original: &str, changes: &[TextChange]) -> Option<String> {
    let mut result = original.to_string();
    let mut ordered = changes.to_vec();
    ordered.sort_by_key(|left| std::cmp::Reverse(left.old_start));
    for change in ordered {
        let from = byte_index(&result, change.old_start)?;
        let to = byte_index(&result, change.old_end)?;
        if from > to || to > result.len() {
            return None;
        }
        result.replace_range(from..to, &change.new_text);
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::{apply_all, large_line_changes, line_changes, TextChange};

    fn change(
        id: usize,
        old_start: usize,
        old_end: usize,
        old_text: &str,
        new_text: &str,
    ) -> TextChange {
        TextChange {
            id,
            old_start,
            old_end,
            old_text: old_text.into(),
            new_text: new_text.into(),
        }
    }

    #[test]
    fn replacement_uses_utf16_offsets() {
        let original = "Привет мир\nВторая строка\n";
        let revised = "Привет, мир\nВторая строка\n";
        let changes = line_changes(original, revised).unwrap();
        assert_eq!(
            changes,
            vec![change(
                0,
                0,
                "Привет мир\n".encode_utf16().count(),
                "Привет мир\n",
                "Привет, мир\n"
            )]
        );
    }

    #[test]
    fn insertion_and_deletion_are_separate_changes() {
        let original = "one\ntwo\nfour\n";
        let revised = "one\nthree\nfour\nfive\n";
        let changes = line_changes(original, revised).unwrap();
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].old_text, "two\n");
        assert_eq!(changes[0].new_text, "three\n");
        assert_eq!(changes[1].old_text, "");
        assert_eq!(changes[1].new_text, "five\n");
        assert!(changes[1].old_start == changes[1].old_end);
    }

    #[test]
    fn equal_text_produces_no_changes() {
        assert!(line_changes("same\n", "same\n").unwrap().is_empty());
        assert!(line_changes("", "").unwrap().is_empty());
    }

    fn apply_selected(original: &str, changes: &[TextChange], selected: &[usize]) -> String {
        let selected = changes
            .iter()
            .filter(|change| selected.contains(&change.id))
            .cloned()
            .collect::<Vec<_>>();
        apply_all(original, &selected).unwrap()
    }

    #[test]
    fn only_selected_changes_are_applied() {
        let original = "Привет мир\nВторая строка\nТретья строка\nЧетвёртая строка\n";
        let revised = "Привет, мир\nВторая строка\nТретья строка\nЧетвёртая строка!\n";
        let changes = line_changes(original, revised).unwrap();
        assert_eq!(changes.len(), 2);
        assert_eq!(
            apply_selected(original, &changes, &[0]),
            "Привет, мир\nВторая строка\nТретья строка\nЧетвёртая строка\n"
        );
        assert_eq!(
            apply_selected(original, &changes, &[1]),
            "Привет мир\nВторая строка\nТретья строка\nЧетвёртая строка!\n"
        );
        assert_eq!(apply_selected(original, &changes, &[0, 1]), revised);
        assert_eq!(apply_selected(original, &changes, &[]), original);
    }

    #[test]
    fn oversized_diff_is_rejected() {
        let original = "a".repeat(super::MAX_DIFF_BYTES + 1);
        assert_eq!(
            line_changes(&original, "").unwrap_err().code,
            "diff_too_large"
        );
    }

    #[test]
    fn history_diff_allows_large_text() {
        let original = "a".repeat(super::MAX_DIFF_BYTES + 1) + "\n";
        let revised = original.clone() + "b\n";
        assert_eq!(
            line_changes(&original, &revised).unwrap_err().code,
            "diff_too_large"
        );
        assert_eq!(large_line_changes(&original, &revised).unwrap().len(), 1);
    }
}
