//! sLINO в окне: ядро (те же модули, что у консоли) + мост ui-bridge + интерфейс из `ui/`.
//!
//! Интерфейс зовёт две команды:
//! - `core_call(name, args)` — запрос ядра по имени (ответ JSON или ошибка-строка);
//! - `core_on(name, channel)` — подписка на поток ядра через Tauri Channel.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;

use mod_ui_bridge::{UiBridge, UiHandle};
use serde_json::Value;
use tauri::ipc::Channel;
use tauri::{Manager, State};

#[tauri::command]
async fn core_call(core: State<'_, UiHandle>, name: String, args: Value) -> Result<Value, String> {
    core.call(&name, args).await
}

#[tauri::command]
fn core_on(core: State<'_, UiHandle>, name: String, channel: Channel<Value>) -> Result<(), String> {
    core.on(&name, Box::new(move |v| channel.send(v).is_ok()))
}

/// Держит ядро живым, пока живо приложение.
struct Core(#[allow(dead_code)] Arc<core_runtime::Runtime>);

fn main() {
    tauri::Builder::default()
        // Размер и место между запусками помнит только главное окно. Отдельные окна (настройки, карточка,
        // тред, чат) открываются своим размером по центру экрана: восстановленный размер у них раздувался.
        .plugin(tauri_plugin_window_state::Builder::default().with_filter(|label| label == "main").build())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let data = slino_cli::default_data_dir();
            let (ui, handle) = UiBridge::new();
            let rt = tauri::async_runtime::block_on(async move { slino_cli::builder(&data, slino_cli::Deps::default())?.module(ui).start() })?;
            app.manage(Core(rt));
            app.manage(handle);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![core_call, core_on])
        .run(tauri::generate_context!())
        .expect("sLINO: не удалось запустить окно");
}
