use serde::{Deserialize, Serialize};
use similar::{DiffOp, TextDiff};

pub const MAX_DIFF_BYTES: usize = 1_000_000;
pub const MAX_DIFF_CHANGES: usize = 1_000;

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
    if original.len() > MAX_DIFF_BYTES || revised.len() > MAX_DIFF_BYTES {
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
        if changes.len() >= MAX_DIFF_CHANGES {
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

#[cfg(test)]
mod tests {
    use super::{line_changes, TextChange};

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

    fn byte_index(text: &str, utf16_offset: usize) -> usize {
        let mut offset = 0;
        for (index, character) in text.char_indices() {
            if offset >= utf16_offset {
                return index;
            }
            offset += character.len_utf16();
        }
        text.len()
    }

    fn apply_selected(original: &str, changes: &[TextChange], selected: &[usize]) -> String {
        let mut result = original.to_string();
        let mut selected = changes
            .iter()
            .filter(|change| selected.contains(&change.id))
            .collect::<Vec<_>>();
        selected.sort_by_key(|change| std::cmp::Reverse(change.old_start));
        for change in selected {
            let from = byte_index(&result, change.old_start);
            let to = byte_index(&result, change.old_end);
            result.replace_range(from..to, &change.new_text);
        }
        result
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
}
