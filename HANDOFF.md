# HANDOFF — Jesse

**Статус:** проект собран, проверен (`tsc`, `vite build`, `cargo check`, `cargo clippy -- -D warnings`), опубликован на GitHub и выпущен первый публичный релиз `v0.1.0`.

- **Репозиторий:** https://github.com/johndoecesko/jesse
- **Релиз `v0.1.0`:** https://github.com/johndoecesko/jesse/releases/tag/v0.1.0 (`Jesse_0.1.0_x64-setup.exe`, `Jesse_0.1.0_x64_en-US.msi`)
- **Лицензия:** Apache License 2.0 ([LICENSE](LICENSE) + [NOTICE](NOTICE) с защитой имени `Jesse` и логотипа `Je`)
- **Локальная папка:** `C:\Users\GRDPR\Nextcloud\private\2_РАЗРАБОТКА\2_jesse`

---

## Архитектура

### Backend (`src-tauri/src/`)
- `lib.rs` / `main.rs` — инициализация Tauri 2.0, `tauri-plugin-dialog`, SQLite в `app_data_dir/jesse.db`, автоподключение MCP-серверов при старте.
- `db/mod.rs` — SQLite-таблицы `profiles`, `chats`, `messages`, `settings`.
- `providers/`:
  - `mod.rs` — trait `LlmProvider` (`stream_chat`, `list_models`).
  - `openai_compat.rs` — OpenRouter, DeepSeek, Ollama, LM Studio, vLLM (`/chat/completions`, `/models`, SSE + tool calls).
  - `anthropic.rs` — Anthropic Messages API (`/v1/messages`, поддержка `https://api.kraber.dev` без `/v1` и прямого Anthropic API).
- `tools/`:
  - `fs.rs` — `read_file`, `list_dir`, `search_files`, `write_file`, `edit_file` с проверкой `canonicalize` и защитой от path traversal.
  - `terminal.rs` — `run_terminal` (`powershell.exe` / `cmd.exe`, UTF-8, `CREATE_NO_WINDOW`, таймаут 60 с).
  - `mcp.rs` — `McpManager` (`stdio` JSON-RPC 2.0 в формате `mcpServers`, поддержка `.cmd`/`npx` на Windows).
- `agent.rs` / `commands.rs` — агентный цикл с потоковой выдачей событий (`chat:delta`, `chat:approval-request`, `chat:tool-result`, `chat:done`, `chat:error`), подтверждением опасных операций и режимом «Автоправка».

### Frontend (`src/`)
- Дизайн-система **Hazmat Amber** (`DESIGN.md`, `src/index.css`): тёмная тема по умолчанию (`#0E0F11` / `#F59E0B`), светлая через `html.light`.
- `components/Titlebar.tsx` — кастомная безрамочная шапка (`40px`), логотип `Je` (`JesseLogo.tsx`), кнопка сайдбара (`Ctrl+B`), выбор профиля, переключатель «Автоправка», нативные кнопки окна.
- `components/Sidebar.tsx` — поиск по чатам, группировка по датам (*Сегодня*, *Вчера*, *Ранее*), выбор Workspace, статус MCP.
- `components/ChatView.tsx`, `ApprovalCard.tsx`, `DiffPreview.tsx`, `MarkdownRenderer.tsx`, `SettingsModal.tsx`.

---

## Команды разработки и сборки

```powershell
npm install
npm run build                                                # tsc + vite build
npm run tauri dev                                            # запуск приложения в dev-режиме
npm run tauri build                                          # локальная сборка .exe / .msi

cargo check --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
```

### Новый релиз на GitHub
```powershell
git tag -a v0.1.1 -m "Jesse v0.1.1"
git push origin v0.1.1
```
Workflow `.github/workflows/release.yml` сам соберёт `.exe` и `.msi` на `windows-latest`.

---

## Важные заметки по окружению
- Для `git` и `gh` в PowerShell при необходимости задавать локальный прокси:
  ```powershell
  $env:HTTPS_PROXY="http://127.0.0.1:10808"
  $env:HTTP_PROXY="http://127.0.0.1:10808"
  ```
- База настроек и ключей приложения хранится локально в `%APPDATA%\dev.jesse.app\jesse.db`.
- Не коммитьте `node_modules/`, `src-tauri/target/`, `dist/` и `*.db` (уже исключены в `.gitignore`).

---

## Что можно сделать дальше
1. Запустить `npm run tauri dev` (перед этим выполнить `npm install` в этой папке), сделать 2 скриншота интерфейса (`docs/screenshots/main-window.png` и `diff-preview.png`) и вернуть блок скриншотов в `README.md`.
2. Протестировать живые подключения к **Kraber**, **OpenRouter**, **DeepSeek**, **Ollama** и **MCP filesystem**.
