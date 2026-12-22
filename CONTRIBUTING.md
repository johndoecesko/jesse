# Участие в разработке (Contributing)

Спасибо за интерес к **Jesse**!

## Требования для локальной разработки

- Windows 11 (x64)
- [Rust](https://rustup.rs/) 1.80+
- [Node.js](https://nodejs.org/) 20+
- Build Tools for Visual Studio (MSVC C++)

## Полезные команды

```bash
npm install
npm run dev           # только фронтенд (Vite)
npm run build         # проверка TypeScript + сборка фронтенда
npm run tauri dev     # запуск приложения в режиме разработки
npm run tauri build   # сборка установщика (.exe / .msi)

cargo check --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
```

## Правила для Pull Request

1. Не коммитьте `.env`, файлы баз данных (`*.db`, `*.sqlite`) и реальные API-ключи.
2. Перед отправкой PR убедитесь, что `npm run build`, `cargo check` и `cargo clippy -- -D warnings` проходят без ошибок и предупреждений.
3. Соблюдайте ограничения безопасности: любые файловые операции должны проверяться относительно активной рабочей папки.
