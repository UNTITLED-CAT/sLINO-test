# sLINO — тестовый каркас чат-клиента Twitch

Ядро на Rust (модули-акторы, шапки взаимодействий, проверочная часть), консольный клиент `slino`.
Архитектура: [ARCHITECTURE.md](ARCHITECTURE.md). Типы для интерфейса на TS: `bindings/ts/` (обновляются при `cargo test`). Журнал и отчёты этапов: [docs/](docs/).

```
cargo test --workspace                                   # все тесты (~2 с без сборки, 47 тестов)
cargo build --release --target x86_64-pc-windows-gnu -p slino-cli   # slino.exe
```

Фикстуры в `fixtures/` взяты из Leafyrino/Chatterino (MIT), см. `fixtures/README.md`.
