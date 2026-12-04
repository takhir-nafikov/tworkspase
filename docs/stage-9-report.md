# Отчёт этапа 9 — стабилизация и выпуск

Статус: автоматическая часть этапа 9 реализована; CI-матрица и установщики подготовлены. Полная приёмка не завершена: macOS/Linux, нативные smoke-тесты, реальные провайдеры, производительность, аудит распространяемого артефакта и LICENSE/CLA остаются открытыми.

## Реализовано

- CI переведён на матрицу Windows/macOS/Linux:
  - TypeScript, frontend build, Vitest, rustfmt, Clippy, cargo tests, cargo build, license checks;
  - установка системных зависимостей WebKitGTK для Linux.
- Добавлен отдельный frontend E2E job с Playwright Chromium.
- Добавлен release-build job для Windows/macOS/Linux (`tauri build --no-bundle`).
- Добавлен Windows installer job с загрузкой MSI/NSIS артефактов.
- Tauri bundle включён: `active: true`, Windows MSI/NSIS, метаданные приложения и иконки.
- Добавлены Vitest и `src/exporters.test.ts`.
- Добавлен Playwright `tests/e2e/landing.spec.ts`.
- Добавлены `npm test`, `npm run test:watch`, `npm run test:e2e`, `npm run build:release`.
- Добавлена матрица приёмки `docs/acceptance-matrix.md`.
- Проверки безопасности путей, импорта, секретов и восстановления остаются в Rust-тестах; `npm audit --omit=dev` сообщает 0 уязвимостей.
- Frontend E2E работает без Tauri IPC: окно закрытия и listeners пропускаются вне Tauri, чтобы landing-экран проверялся в браузере.

## Проверки

- `npm test` — 6 тестов Vitest в 3 файлах, успешно: экспорт, паритет RU/EN, плейсхолдеры, использование ключей.
- `npm run test:e2e` — 3 Playwright Chromium теста, успешно: landing, смена языка, открытие проекта и AI-настроек через mock Tauri IPC.
- `cargo test --workspace --locked` — 64 core + 9 Tauri = 73 теста, успешно.
- `cargo clippy --workspace --all-targets --locked -- -D warnings` — успешно.
- `cargo fmt --all -- --check` — успешно.
- `npx tsc --noEmit` — успешно.
- `npm run build` — успешно; Vite предупреждает о чанках > 500 КБ.
- `npm run check:licenses` — успешно: 569 Cargo-пакетов и 112 npm-пакетов; MPL-2.0 baseline-предупреждения остаются.
- `npm audit --omit=dev` — 0 уязвимостей.
- `cargo audit` — уязвимостей нет. Upstream-предупреждения об unmaintained `chrono`, `proc-macro-error`, `zbus_names`/`zvariant` и unsound `glib` зафиксированы с причинами в `.cargo/audit.toml` и [`dependency-audit.md`](dependency-audit.md); yanked `sha2`/`pin-project-lite` обновлены до `0.11.3`/`0.2.19`.
- `scripts/smoke-native.ps1` добавлен для запуска release-бинарника и снятия памяти без ручного участия.
- `npx tauri build --no-bundle` — release-бинарник Windows собран.
- `npx tauri build` — Windows MSI и NSIS собраны:
  - MSI: `T Workspace_0.1.0_x64_en-US.msi`, 9,50 МиБ;
  - NSIS: `T Workspace_0.1.0_x64-setup.exe`, 7,64 МиБ.
- macOS/Linux сборки и CI-матрица не запускались в этом окружении.
- Замеры RAM/CPU/startup не выполнялись; существующий `scripts/measure-stage0-memory.ps1` остаётся инструментом.

## Что проверено вручную

- Windows release-бинарник и установщики собраны локально.
- Реальный запуск установленного приложения, установка MSI/NSIS и проверка ярлыков не выполнялись.
- Реальные API-провайдеры, keychain на macOS/Linux и WebView-сценарии не проверялись.

## Ограничения

- CI-матрица добавлена, но фактический GitHub Actions run не выполнялся.
- macOS/Linux требуют собственных окружений и системных WebKit-зависимостей.
- Нет полноценного native E2E; Playwright проверяет frontend в браузере, а не WebView.
- Нет автоматического native smoke-теста установленного приложения.
- Установщики не подписаны; обновление и автообновление не настроены.
- Полный аудит транзитивных лицензий и содержимого установщика не завершён.
- LICENSE и CLA не подтверждены владельцем; публикация и приём внешних вкладов не готовы.
- Цели по RAM/CPU/startup не подтверждены замерами release-сборки.
- FB2, реальные переводчики/AI-провайдеры, macOS/Linux и ручные UI-сценарии предыдущих этапов остаются в очереди приёмки.
- В CI Windows installer job может требовать загрузки WiX/NSIS и работает дольше обычных проверок.

## Открытые решения

- Запускать ли полный CI после push и на каких GitHub runners.
- Нужны ли подписанные установщики и какой сертификат использовать.
- Какой драйвер native E2E доступен для Windows/macOS.
- Методика и целевые пороги производительности.
- Финальный текст LICENSE/CLA и порядок публикации.