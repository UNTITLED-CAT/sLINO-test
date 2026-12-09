//! Bootstrap sLINO: разбирает аргументы, собирает ядро, запускает мост консоли.

use std::io::BufRead;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use slino_cli::bridge::{CliBridge, Options, StdPrinter, SystemClipboard};

const USAGE: &str = "\
sLINO — тестовый чат-клиент Twitch (консоль)

Использование:
  slino [--data-dir <папка>] [--json] [--no-color] [--no-links] [--no-login]
  slino inspect [--data-dir <папка>] [--wait <сек>] [--out <файл>]

  --json       сообщения как JSON-строки в stdout (служебное — в stderr)
  --no-color   без цветов     --no-links   без кликабельных ссылок
  --no-login   не показывать экран входа при старте
  inspect      запустить ядро, подождать и вывести отчёт о связях модулей";

#[cfg(windows)]
fn enable_vt() {
    use windows_sys::Win32::System::Console::*;
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut mode = 0;
        if GetConsoleMode(h, &mut mode) != 0 {
            SetConsoleMode(h, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
        }
        SetConsoleOutputCP(65001);
        SetConsoleCP(65001);
    }
}
#[cfg(not(windows))]
fn enable_vt() {}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut data_dir = None;
    let (mut json, mut no_color, mut no_links, mut no_login, mut inspect) = (false, false, false, false, false);
    let mut wait = 3u64;
    let mut out = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--data-dir" => {
                i += 1;
                data_dir = args.get(i).map(PathBuf::from);
            }
            "--json" => json = true,
            "--no-color" => no_color = true,
            "--no-links" => no_links = true,
            "--no-login" => no_login = true,
            "inspect" => inspect = true,
            "--wait" => {
                i += 1;
                wait = args.get(i).and_then(|w| w.parse().ok()).unwrap_or(3);
            }
            "--out" => {
                i += 1;
                out = args.get(i).map(PathBuf::from);
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            "-V" | "--version" => {
                println!("sLINO {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            other => anyhow::bail!("неизвестный аргумент {other}\n\n{USAGE}"),
        }
        i += 1;
    }
    enable_vt();
    let data_dir = data_dir.unwrap_or_else(slino_cli::default_data_dir);
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    rt.block_on(async move {
        if inspect {
            let core = slino_cli::build(&data_dir, None)?;
            tokio::time::sleep(Duration::from_secs(wait)).await;
            let report = core_api::bus::Kernel::report_json(&*core);
            let path = out.unwrap_or_else(|| data_dir.join("inspect.json"));
            std::fs::write(&path, serde_json::to_string_pretty(&report)?)?;
            for l in slino_cli::inspect_summary(&report) {
                println!("{l}");
            }
            println!("Полный отчёт: {}", path.display());
            return Ok(());
        }
        let (in_tx, in_rx) = tokio::sync::mpsc::unbounded_channel();
        std::thread::spawn(move || {
            let stdin = std::io::stdin();
            for line in stdin.lock().lines() {
                match line {
                    Ok(l) => {
                        if in_tx.send(l).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            let _ = in_tx.send("/quit".into());
        });
        let (quit_tx, quit_rx) = tokio::sync::oneshot::channel();
        let bridge = CliBridge {
            input: in_rx,
            printer: Arc::new(StdPrinter { json }),
            opts: Options { json, color: if no_color { Some(false) } else { None }, links: if no_links { Some(false) } else { None }, login_screen: !no_login },
            quit: Some(quit_tx),
            clipboard: Arc::new(SystemClipboard),
        };
        let _core = slino_cli::build(&data_dir, Some(bridge))?;
        let _ = quit_rx.await;
        anyhow::Ok(())
    })?;
    // Соединения и потоки закрываем вместе с процессом.
    std::process::exit(0);
}
