# Jesse

[![Rust](https://img.shields.io/badge/Rust-1.80%2B-orange?logo=rust)](https://www.rust-lang.org/)
[![Tauri](https://img.shields.io/badge/Tauri-2.0-24C8DB?logo=tauri)](https://v2.tauri.app/)
[![Platform](https://img.shields.io/badge/Windows-11-0078D6?logo=windows)](https://www.microsoft.com/windows)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](LICENSE)

**Jesse** — лёгкий локальный AI-напарник для Windows 11 на базе **Rust** и **Tauri 2.0**. Работает с любыми сторонними LLM-шлюзами и локальными моделями, умеет править файлы на диске с визуальным diff, запускать команды в терминале и подключать MCP-серверы.

> Вся история чатов, настройки и ключи хранятся локально в SQLite. Никакой телеметрии, облачных аккаунтов и тяжёлого Electron.

---

## Возможности

- **Минимальный расход ресурсов:** использует системный WebView2 в Windows 11 вместо встроенного браузера Chromium.
- **Любые провайдеры и шлюзы:**
  - **OpenAI-совместимый API** (`/v1/chat/completions`) — OpenRouter, DeepSeek, Ollama, LM Studio, vLLM и кастомные шлюзы.
  - **Anthropic Messages API** (`/v1/messages`) — прямой Anthropic API и сторонние шлюзы (например, `api.kraber.dev`).
  - Несколько профилей подключений с быстрым переключением.
- **Работа с файлами на диске:** выбор рабочей папки (Workspace), чтение, поиск, создание и точечная правка файлов с карточкой визуального diff и подтверждением перед применением.
- **Терминал Windows:** выполнение команд через PowerShell / cmd в рабочей папке (UTF-8, без мигающих консольных окон) с обязательным подтверждением пользователя.
- **Поддержка MCP (Model Context Protocol):** подключение внешних инструментов по транспорту `stdio` в стандартном формате `mcpServers`.
- **Русский интерфейс:** светлая и тёмная темы, рендеринг Markdown, подсветка кода и таблиц.

---

## Скриншоты

![Главное окно Jesse](docs/screenshots/main-window.png)
![Подтверждение правок с diff](docs/screenshots/diff-preview.png)

---

## Установка

### Готовый установщик (Windows 11)
1. Передите в раздел [Releases](../../releases).
2. Скачайте актуальный `Jesse_x.x.x_x64-setup.exe` (или `.msi`).
3. Запустите установку.

### Сборка из исходников
Потребуются установленные [Rust](https://rustup.rs/), [Node.js 20+](https://nodejs.org/) и Build Tools for Visual Studio (C++).

```bash
git clone https://github.com/johndoecesko/jesse.git
cd jesse
npm install
npm run tauri dev     # запуск в режиме разработки
npm run tauri build   # сборка релизного установщика (.exe / .msi)
```

---

## Быстрая настройка

### 1. Подключение шлюза (примеры профилей)
Откройте **Настройки → Профили моделей → Добавить**:

| Провайдер | Протокол | Base URL | Примечание |
| --- | --- | --- | --- |
| **Kraber** | Anthropic Messages | `https://api.kraber.dev` | Указывайте без `/v1` на конце |
| **OpenRouter** | OpenAI-совместимый | `https://openrouter.ai/api/v1` | Поддерживает загрузку списка моделей |
| **DeepSeek** | OpenAI-совместимый | `https://api.deepseek.com/v1` | Ключ из личного кабинета |
| **Ollama (локально)** | OpenAI-совместимый | `http://localhost:11434/v1` | API-ключ можно оставить пустым |

### 2. Подключение MCP-серверов
В разделе **Настройки → MCP-серверы** используется стандартный формат `mcpServers`:

```json
{
  "mcpServers": {
    "filesystem": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "C:\\Projects"]
    }
  }
}
```

---

## Безопасность

- Все файловые операции ограничены выбранной рабочей папкой (защита от path traversal).
- Правки файлов, запуск команд в терминале и вызовы MCP-инструментов по умолчанию требуют явного подтверждения в интерфейсе.
- API-ключи хранятся только локально в AppData и не попадают в логи.

---

## Структура проекта

```text
jesse/
├── .github/
│   ├── ISSUE_TEMPLATE/
│   │   ├── bug_report.md
│   │   └── feature_request.md
│   └── workflows/
│       ├── ci.yml                # cargo check, clippy, сборка фронтенда
│       └── release.yml           # автосборка .exe / .msi под Windows 11 по тегу v*
├── docs/
│   └── screenshots/              # скриншоты интерфейса для README
├── src/                          # Frontend (React + TypeScript + Vite + Tailwind)
├── src-tauri/                    # Backend (Rust + Tauri 2.0 + SQLite + MCP)
│   ├── icons/
│   ├── src/
│   │   ├── providers/            # LlmProvider trait, openai_compat, anthropic
│   │   ├── tools/                # ToolRegistry, файлы, терминал, MCP-клиент
│   │   ├── db/                   # SQLite-хранилище
│   │   └── main.rs
│   ├── Cargo.toml
│   └── tauri.conf.json
├── .gitignore
├── CHANGELOG.md
├── CONTRIBUTING.md
├── LICENSE                       # Apache 2.0
├── NOTICE
├── README.md
└── TASK.md                       # ТЗ для агентской разработки
```

---

## Лицензия

Проект распространяется под лицензией [Apache 2.0](LICENSE).
