# TASK.md — Техническое задание на разработку Jesse

## Цель
Создать лёгкое десктопное приложение **Jesse** для Windows 11 на **Rust + Tauri 2.0 + React/TypeScript** — локальный AI-напарник для работы с кодом, файлами, терминалом и MCP-серверами.

## Архитектура
1. **Хранилище (`src-tauri/src/db/`)**: SQLite в `AppData` (`profiles`, `chats`, `messages`, `settings`). API-ключи шифруются через DPAPI и не логируются.
2. **Провайдеры LLM (`src-tauri/src/providers/`)**:
   - `LlmProvider` trait с методами `stream_chat` и `list_models`.
   - `openai_compat`: OpenRouter, DeepSeek, Ollama, LM Studio, vLLM.
   - `anthropic`: прямой Anthropic API и шлюзы (например, `https://api.kraber.dev`).
3. **Инструменты (`src-tauri/src/tools/`)**:
   - `fs`: `read_file`, `list_dir`, `search_files`, `write_file`, `edit_file` со строгой проверкой выхода за пределы Workspace.
   - `terminal`: `run_terminal` (PowerShell / cmd, UTF-8, `CREATE_NO_WINDOW`, таймаут 60 с).
   - `mcp`: `McpManager` (`stdio` JSON-RPC 2.0, формат `mcpServers`).
4. **Агентный цикл (`src-tauri/src/agent.rs`)**: стриминг ответов в UI через Tauri events, пауза на подтверждение опасных инструментов (`write_file`, `edit_file`, `run_terminal`, `mcp__*`), отмена генерации.
5. **Интерфейс (`src/`)**: русскоязычный UI, светлая и тёмная темы, рендеринг Markdown + diff-превью в карточке подтверждения, модальное окно настроек (Профили моделей, MCP-серверы, Общие).
