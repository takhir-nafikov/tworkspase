# ADR-0004: Initial project schema and settings separation

- Status: accepted for Stage 1
- Decision date: 2026-11-26

## Context

The application needs a portable, versioned empty-project format and separate global and project settings. Persistent metadata should stay small and should not contain credentials.

## Decision

Version 1 `project.json` contains `schema_version` and `name`. The project folder contains `originals/`, `translations/`, `exports/`, `dictionary/`, `.workspace/`, and `.history/`.

Project-scoped presentation preferences live in `.workspace/settings.json`, with their own `schema_version`; the initial field is an optional reader font size. Global `settings.json` lives in Tauri's per-user application config directory and stores locale, theme mode, and up to ten recent project paths. Credentials are excluded.

## Consequences

- Unknown project schema versions and malformed manifests/settings produce typed domain errors surfaced through IPC.
- Project creation writes into a staging directory and renames it into place only after the initial structure is complete.
- Locale and theme preferences follow the user across projects; project presentation overrides remain with the project.
- Schema migration beyond rejecting unsupported versions is future work.
