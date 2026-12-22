# Changelog

Все заметные изменения в проекте **Jesse** фиксируются в этом файле.

## [0.1.0] — 2026-12-23

### Добавлено
- Каркас приложения на базе Rust + Tauri 2.0 + React + TypeScript + Tailwind CSS.
- Локальное хранилище SQLite (`jesse.db` в AppData) для профилей моделей, чатов, сообщений и настроек.
- Поддержка провайдеров:
  - **OpenAI-совместимый API** (`/v1/chat/completions`, `/v1/models`, SSE-стриминг и tool calls).
  - **Anthropic Messages API** (`/v1/messages`, SSE-стриминг и tool_use/tool_result).
- Инструменты работы с рабочей папкой (Workspace) с защитой от path traversal: чтение, листинг, поиск, запись и точечная правка с визуальным diff.
- Выполнение команд в терминале Windows (PowerShell / cmd, UTF-8, `CREATE_NO_WINDOW`).
- Клиент MCP (Model Context Protocol) по транспорту `stdio` в формате `mcpServers`.
- Система подтверждения опасных действий (запись/правка файлов, терминал, MCP-инструменты).
- Русскоязычный интерфейс со светлой и тёмной темами, рендерингом Markdown и подсветкой кода.
