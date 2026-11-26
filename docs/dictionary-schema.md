# Project dictionary data format

Each project stores its dictionary in `dictionary/dictionary.sqlite`. SQLite schema version is stored in `PRAGMA user_version`; schema version 1 is created on first access. The database remains inside its project's existing `dictionary/` directory.

## Entry fields

| Field | Required | Stored form |
| --- | --- | --- |
| `id` | generated | Integer primary key |
| `expression` | yes | User-entered expression |
| `translation` | yes | Main translation |
| `additional_values` | no | JSON array of strings |
| `source_language` | yes | Language code or name |
| `target_language` | yes | Language code or name |
| `context` | no | Context text |
| `source_document` | no | Project-relative document path |
| `source_chapter` | no | Chapter label |
| `note` | no | Personal note |
| `tags` | no | JSON array of strings; new form entries default to `name` |
| `created_unix_ms`, `modified_unix_ms` | generated | Unix milliseconds |

Duplicate identity is the expression after whitespace collapse and Unicode lowercase, plus the source/target language pair. The app rejects a duplicate and provides a way to load the existing row for review and explicit augmentation. It does not merge imported rows automatically.

## JSON interchange

JSON export is a UTF-8 array of entry objects. It includes the generated `id` and timestamps; import ignores incoming IDs and timestamps and assigns new values. `additional_values` and `tags` are arrays of strings.

## CSV interchange

CSV uses a UTF-8 header row and RFC-compatible quoting. Columns are `expression`, `translation`, `additional_values`, `source_language`, `target_language`, `context`, `source_document`, `source_chapter`, `note`, and `tags`. The `additional_values` and `tags` cells contain JSON arrays so commas and quotes in values round-trip without a custom separator. IDs and timestamps are generated on import.

Import continues past invalid rows and duplicate entries and reports row numbers, skipped duplicates, and invalid rows. Duplicate issues let the user load the corresponding existing entry into the editor and decide which additions to save.

## Morphology and highlighting

Snowball stemming is applied to English and Russian source-language expressions. Other language codes use exact, case-insensitive matching. Highlighting checks Unicode letter, mark, number, and underscore boundaries, so a term is not highlighted inside a larger word. Highlight tags are project-local and initially contain `name`; users can change the selected tags in the dictionary view. Morphological matching is debounced and limited to visible editor ranges.
