# HANDOFF — Jesse

[Репозиторий](https://github.com/johndoecesko/jesse) · [Релизы](https://github.com/johndoecesko/jesse/releases) · [Планы](ROADMAP.md)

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

- `context.rs` — параметры профиля, оценка токенов, выбор целых диалогов в пределах окна. SQLite хранит границу контекста и статистику каждого чата.
- `project.rs` — подсказка файлов для `@` (crate `ignore`), чтение вложений и правила из `AGENTS.md` / `CLAUDE.md`.
- `images.rs` — проверка и уменьшение изображений из буфера обмена, хранение в таблице `images`.
- `secrets.rs` — шифрование API-ключей через DPAPI. Старые ключи шифруются в `db::protect_saved_keys` при открытии базы.
- `chatgpt.rs` и `providers/chatgpt.rs` — вход через ChatGPT (OAuth с PKCE, регистрация при первом входе) и запросы по подписке через Responses API. [Документация OpenAI](https://developers.openai.com/siwc/token-sharing-open-source).
- `undo.rs` — откат правок задачи по журналу `file_changes` в SQLite, построчное слияние на основе `similar`.
- `errors.rs` — понятный текст для ошибок ответа модели. Команда `retry_message` продолжает прерванный запрос без нового сообщения в истории.
- `updates.rs` — проверка версии, загрузка и проверка подписи обновления через Tauri.

### Frontend (`src/`)
- Дизайн-система **Hazmat Amber** (`DESIGN.md`, `src/index.css`): тёмная тема по умолчанию (`#0E0F11` / `#F59E0B`), светлая через `html.light`.
- `components/Titlebar.tsx` — кастомная безрамочная шапка (`40px`), логотип `Je` (`JesseLogo.tsx`), кнопка сайдбара (`Ctrl+B`), выбор профиля, переключатель «Автоправка», нативные кнопки окна.
- `components/Sidebar.tsx` — поиск по чатам, группировка по датам (*Сегодня*, *Вчера*, *Ранее*), выбор Workspace, статус MCP.
- `attachments.ts` — вложения в тексте сообщения: сборка для модели и разбор для плашек (`AttachedFiles.tsx`).
- `components/ChatView.tsx`, `ActivityStatus.tsx`, `ErrorCard.tsx`, `ApprovalCard.tsx`, `DiffPreview.tsx`, `MarkdownRenderer.tsx`, `SettingsModal.tsx`.

---

## Команды разработки и сборки

```powershell
npm ci
npm run build                                                # tsc + vite build
npm run tauri dev                                            # запуск приложения в dev-режиме
npm run tauri build                                          # локальная сборка .exe / .msi

cargo test --locked --lib --manifest-path src-tauri/Cargo.toml
cargo check --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
```

### Выпуск версии

1. Сверьте версии в package.json, package-lock.json, Cargo.toml, Cargo.lock и tauri.conf.json. Обновите CHANGELOG.
2. Проверьте CI для коммита и отправьте тег `vX.Y.Z`. Workflow release.yml создаёт черновик с установщиками Windows и `latest.json`. Для подписания используется Actions secret `TAURI_SIGNING_PRIVATE_KEY`. Открытый ключ зафиксирован в tauri.conf.json. Не заменяйте его без плана перехода для старых клиентов.
3. Проверьте версию, ссылки, подпись и установку на тестовой машине. После проверки опубликуйте черновик. Клиенты увидят обновление через Releases/latest после публикации.

Обычная локальная сборка не требует ключа. Дополнительный файл `src-tauri/tauri.release.conf.json` включает создание пакетов для обновления. Подпись Tauri используется механизмом обновлений и не заменяет Windows Authenticode.

### Что проверить перед публикацией

- Локальную модель, внешний шлюз и MCP на тестовом проекте.
- Переключение чатов во время подтверждения, отмену и конфликт изменения файла.
- Расчёт стоимости при смене профиля, команды `/compact` и `/restore`.
- Переход на следующую подписанную версию с сохранением SQLite.
