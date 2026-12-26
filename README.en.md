# Jesse

[![CI](https://github.com/johndoecesko/jesse/actions/workflows/ci.yml/badge.svg)](https://github.com/johndoecesko/jesse/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/johndoecesko/jesse)](https://github.com/johndoecesko/jesse/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/johndoecesko/jesse/total)](https://github.com/johndoecesko/jesse/releases)
[![License](https://img.shields.io/badge/license-Apache%202.0-blue)](LICENSE)

[Русский](README.md) · [Download for Windows x64](https://github.com/johndoecesko/jesse/releases/latest) · [Roadmap](ROADMAP.md)

Jesse is a Windows 11 desktop coding assistant built with Rust, Tauri 2 and React. Connect a local model or a hosted API, open a project folder and review proposed edits line by line. The interface is currently in Russian.

![Review a proposed change in Jesse](docs/screenshots/demo.gif)

The demo uses a sample conversation in the main branch UI. [Chat](docs/screenshots/main-window.png) · [Diff](docs/screenshots/diff-preview.png) · [Model settings](docs/screenshots/profile.png)

## Getting started

1. Download the latest setup executable or MSI from [Releases](https://github.com/johndoecesko/jesse/releases).
2. Open **Настройки → Профили моделей**. Enter the endpoint, model name and API key if required. Select the profile and a workspace.
3. Ask a question. Review diffs before selecting **Применить**. Terminal and MCP actions require approval. Auto-edit skips approval for file changes.

Type `@` and part of a name to attach a workspace file. Files matched by `.gitignore` are not suggested. Jesse adds the first 16 KB of `AGENTS.md` from the workspace root to every request, or `CLAUDE.md` if the former is missing or empty. Check this file in repositories you do not trust before enabling auto-edit.

Sign in with ChatGPT under **Настройки → Профили моделей** to use a Plus or Pro plan instead of an API key. Usage and the per-app limit are managed in ChatGPT. Jesse never switches billing on its own.

Paste a screenshot with `Ctrl+V`, up to 10 images per message. Images are reduced to 2000 pixels on the long side, stored locally and sent with every request while the message fits the context. Clear **Модель принимает изображения** in the profile for models without image support.

Each task lists the files it changed. **Откатить** restores them while keeping your own edits to other lines. If you changed the same lines, the file is left as is and Jesse says so. Changes made by terminal commands or MCP tools are not undone. File contents before and after each edit are stored in the local SQLite database until the chat is deleted.

| Protocol | Example base URL | Verification |
| --- | --- | --- |
| OpenAI-compatible | `http://localhost:11434/v1` for Ollama or `https://openrouter.ai/api/v1` | Local SSE fixture with usage |
| Anthropic Messages | `https://api.anthropic.com` | Local SSE fixture with cumulative usage |

These tests cover the adapters. Live services have not been verified for this version. Set up MCP stdio servers using the [JSON example](README.md#2-подключение-mcp-серверов).

## Context and billing in 0.2.0

Configure your context window, output reserve, timeout, temperature, instructions and both USD prices per million tokens in the profile. Defaults are 32,768 tokens, a 4,096-token output reserve and a 120-second timeout. Enable streaming usage only if your gateway supports it.

The meter shows the last input relative to its window. Arrows show cumulative chat usage since upgrading. An ≈ indicates estimated tokens when provider data is missing. Prices exclude caching discounts and surcharges. Missing prices prevent a full chat total.

Jesse drops the oldest complete turns from outgoing requests to fit the estimated budget. Send `/compact` to exclude existing history or `/restore` to re-enable it within the budget. Neither command deletes messages or calls a model.

## Data and updates

SQLite stores messages and settings locally in plaintext, including tokens in the MCP configuration. Profile API keys are encrypted with Windows DPAPI for your Windows account. Enter them again on another computer. A hosted model receives the included messages, attachments and tool output. Terminal commands and MCP servers run with your user permissions. Review actions and use trusted servers.

From 0.2.0, **Настройки → Общие** offers manual and optional startup update checks via GitHub. Installation requires your confirmation and a valid signed package. Older clients need a manual upgrade. The updater requires a published release with `latest.json`.

## Build and test

Install Node.js 20+, stable Rust and Visual Studio C++ Build Tools on Windows. From the repository root run

```sh
npm ci
npm run tauri dev
npm run build
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib
npm run tauri build
```

[Apache 2.0](LICENSE) · [Notice](NOTICE) · [Contributing](CONTRIBUTING.md)
