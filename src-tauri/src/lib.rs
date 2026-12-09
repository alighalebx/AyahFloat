pub mod asr;
pub mod audio;
pub mod quran;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WindowEvent, Wry,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::asr::pipeline::{download_whisper_model, AudioAsrPipeline, ModelStatus};
use crate::asr::resolve_model_path;
use crate::audio::resampler::DEFAULT_VAD_RMS_THRESHOLD;
use crate::audio::{list_audio_processes, resolve_process_root_pid, AudioProcessInfo, CaptureTarget};
use crate::quran::{AyahMatch, QuranDb, RecitationStateMachine};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlaySettings {
    pub font_size: u32,
    pub bg_opacity: f64,
    pub show_translation: bool,
    pub target_process: Option<String>,
}

impl Default for OverlaySettings {
    fn default() -> Self {
        Self {
            font_size: 32,
            bg_opacity: 0.65,
            show_translation: false,
            target_process: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InitialState {
    pub settings: OverlaySettings,
    pub is_locked: bool,
    pub is_listening: bool,
    pub status: String,
    pub model_status: ModelStatus,
    pub quran_count: usize,
    pub full_quran_loaded: bool,
    pub last_ayah: Option<AyahMatch>,
}

pub struct AppState {
    pub is_locked: AtomicBool,
    pub settings: Arc<Mutex<OverlaySettings>>,
    pub lock_menu_item: Mutex<Option<MenuItem<Wry>>>,
    pub quran_db: Arc<QuranDb>,
    pub state_machine: Arc<Mutex<RecitationStateMachine>>,
    pub pipeline: Arc<Mutex<AudioAsrPipeline>>,
    pub models_dir: PathBuf,
    pub last_ayah: Arc<Mutex<Option<AyahMatch>>>,
}

fn build_model_status(models_dir: &PathBuf) -> ModelStatus {
    let resolved = resolve_model_path(models_dir);
    ModelStatus {
        ready: resolved.is_some(),
        model_name: resolved
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(|s| s.to_string()),
        model_path: resolved.map(|p| p.display().to_string()),
        models_dir: models_dir.display().to_string(),
    }
}

pub fn set_click_through_lock(app: &AppHandle, locked: bool) -> Result<bool, String> {
    let state = app.state::<AppState>();
    state.is_locked.store(locked, Ordering::SeqCst);

    if let Some(main_win) = app.get_webview_window("main") {
        main_win
            .set_ignore_cursor_events(locked)
            .map_err(|e| format!("Failed to update ignore_cursor_events: {e}"))?;
    }

    if let Ok(guard) = state.lock_menu_item.lock() {
        if let Some(item) = guard.as_ref() {
            let label = if locked {
                "Unlock Click-Through (Ctrl+Shift+L)"
            } else {
                "Lock Click-Through (Ctrl+Shift+L)"
            };
            let _ = item.set_text(label);
        }
    }

    let _ = app.emit("lock-changed", locked);
    Ok(locked)
}

pub fn toggle_controls(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("controls") {
        let visible = win.is_visible().unwrap_or(false);
        if visible {
            let _ = win.hide();
        } else {
            let _ = win.show();
            let _ = win.set_focus();
        }
    }
}

pub fn toggle_overlay_visibility(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let visible = win.is_visible().unwrap_or(true);
        if visible {
            let _ = win.hide();
        } else {
            let _ = win.show();
        }
    }
}

#[tauri::command]
fn get_initial_state(state: State<'_, AppState>) -> InitialState {
    let settings = state
        .settings
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    let is_locked = state.is_locked.load(Ordering::SeqCst);
    let is_listening = state
        .pipeline
        .lock()
        .map(|p| p.is_running())
        .unwrap_or(false);
    let model_status = build_model_status(&state.models_dir);
    let status = if is_listening {
        "listening".to_string()
    } else if !model_status.ready {
        "model_missing".to_string()
    } else {
        "idle".to_string()
    };
    let last_ayah = state
        .last_ayah
        .lock()
        .ok()
        .and_then(|g| g.clone());

    InitialState {
        settings,
        is_locked,
        is_listening,
        status,
        model_status,
        quran_count: state.quran_db.len(),
        full_quran_loaded: state.quran_db.is_full_dataset(),
        last_ayah,
    }
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> OverlaySettings {
    state
        .settings
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default()
}

#[tauri::command]
fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: OverlaySettings,
) -> Result<OverlaySettings, String> {
    {
        let mut guard = state
            .settings
            .lock()
            .map_err(|_| "Settings mutex poisoned".to_string())?;
        *guard = settings.clone();
    }
    let _ = app.emit("settings-changed", &settings);
    Ok(settings)
}

#[tauri::command]
fn set_lock(app: AppHandle, locked: bool) -> Result<bool, String> {
    set_click_through_lock(&app, locked)
}

#[tauri::command]
fn get_lock(state: State<'_, AppState>) -> bool {
    state.is_locked.load(Ordering::SeqCst)
}

#[tauri::command]
fn toggle_controls_window(app: AppHandle) {
    toggle_controls(&app);
}

#[tauri::command]
fn toggle_overlay_window(app: AppHandle) {
    toggle_overlay_visibility(&app);
}

#[tauri::command]
fn list_processes() -> Vec<AudioProcessInfo> {
    list_audio_processes()
}

#[tauri::command]
fn get_model_status(state: State<'_, AppState>) -> ModelStatus {
    build_model_status(&state.models_dir)
}

#[tauri::command]
async fn download_model(
    app: AppHandle,
    state: State<'_, AppState>,
    variant: Option<String>,
) -> Result<ModelStatus, String> {
    let models_dir = state.models_dir.clone();
    let selected = variant.unwrap_or_else(|| "quran".to_string());
    let status = download_whisper_model(app.clone(), models_dir, selected).await?;
    let _ = app.emit("status-changed", "idle");
    Ok(status)
}

#[tauri::command]
async fn start_listening(app: AppHandle, state: State<'_, AppState>) -> Result<String, String> {
    let target_proc = state
        .settings
        .lock()
        .ok()
        .and_then(|s| s.target_process.clone())
        .filter(|s| !s.trim().is_empty());

    let target = match target_proc {
        Some(name) => {
            let root_pid = resolve_process_root_pid(&name).ok_or_else(|| {
                format!(
                    "Process '{name}' is not currently running. Open it first or select Default System Audio."
                )
            })?;
            CaptureTarget::ProcessTree { name, root_pid }
        }
        None => CaptureTarget::DefaultLoopback,
    };

    let models_dir = state.models_dir.clone();
    let quran_db = state.quran_db.clone();
    let state_machine = state.state_machine.clone();
    let last_ayah = state.last_ayah.clone();
    let pipeline = state.pipeline.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let mut guard = pipeline
            .lock()
            .map_err(|_| "Pipeline mutex poisoned".to_string())?;
        guard.start(
            app,
            models_dir,
            quran_db,
            state_machine,
            last_ayah,
            target,
            DEFAULT_VAD_RMS_THRESHOLD,
        )
    })
    .await
    .map_err(|e| format!("Failed to join start task: {e}"))?
}

#[tauri::command]
async fn stop_listening(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let pipeline = state.pipeline.clone();
    let state_machine = state.state_machine.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let mut guard = pipeline
            .lock()
            .map_err(|_| "Pipeline mutex poisoned".to_string())?;
        guard.stop(&app, &state_machine);
        Ok::<(), String>(())
    })
    .await
    .map_err(|e| format!("Failed to join stop task: {e}"))?
}

#[tauri::command]
fn emit_preview_ayah(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let entry = state
        .quran_db
        .find_index(1, 2)
        .and_then(|idx| state.quran_db.get(idx))
        .or_else(|| state.quran_db.get(0))
        .ok_or_else(|| "Quran database is empty".to_string())?;

    let preview = AyahMatch {
        surah_name: entry.surah_name_ar.clone(),
        surah_name_en: entry.surah_name_en.clone(),
        surah_number: entry.surah_number,
        ayah_number: entry.ayah_number,
        text_uthmani: entry.text_uthmani.clone(),
        text_en: entry.text_en.clone(),
        confidence: 1.0,
        mode: "preview".to_string(),
    };

    if let Ok(mut guard) = state.last_ayah.lock() {
        *guard = Some(preview.clone());
    }
    let _ = app.emit("ayah-matched", &preview);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            get_initial_state,
            get_settings,
            update_settings,
            set_lock,
            get_lock,
            toggle_controls_window,
            toggle_overlay_window,
            list_processes,
            get_model_status,
            download_model,
            start_listening,
            stop_listening,
            emit_preview_ayah,
        ])
        .setup(|app| {
            let handle = app.handle().clone();

            // Resolve Quran DB candidate paths
            let mut db_candidates = Vec::new();
            if let Ok(res_dir) = app.path().resource_dir() {
                db_candidates.push(res_dir.join("resources").join("quran.json"));
                db_candidates.push(res_dir.join("quran.json"));
            }
            if let Ok(data_dir) = app.path().app_data_dir() {
                db_candidates.push(data_dir.join("quran.json"));
            }
            db_candidates.push(PathBuf::from("resources/quran.json"));
            db_candidates.push(PathBuf::from("src-tauri/resources/quran.json"));
            db_candidates.push(
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("resources")
                    .join("quran.json"),
            );

            let quran_db = Arc::new(QuranDb::load_from_paths(&db_candidates));

            let models_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join("models");
            let _ = std::fs::create_dir_all(&models_dir);

            app.manage(AppState {
                is_locked: AtomicBool::new(false),
                settings: Arc::new(Mutex::new(OverlaySettings::default())),
                lock_menu_item: Mutex::new(None),
                quran_db,
                state_machine: Arc::new(Mutex::new(RecitationStateMachine::default())),
                pipeline: Arc::new(Mutex::new(AudioAsrPipeline::default())),
                models_dir,
                last_ayah: Arc::new(Mutex::new(None)),
            });

            // Intercept close on controls window so closing hides it instead of exiting app.
            if let Some(controls_win) = app.get_webview_window("controls") {
                let controls_ref = controls_win.clone();
                controls_win.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = controls_ref.hide();
                    }
                });
            }

            // System tray setup
            let open_controls_i =
                MenuItem::with_id(app, "open_controls", "Open Controls", true, None::<&str>)?;
            let toggle_lock_i = MenuItem::with_id(
                app,
                "toggle_lock",
                "Lock Click-Through (Ctrl+Shift+L)",
                true,
                None::<&str>,
            )?;
            let toggle_overlay_i =
                MenuItem::with_id(app, "toggle_overlay", "Show/Hide Overlay", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;

            if let Ok(mut guard) = app.state::<AppState>().lock_menu_item.lock() {
                *guard = Some(toggle_lock_i.clone());
            }

            let tray_menu = Menu::with_items(
                app,
                &[&open_controls_i, &toggle_lock_i, &toggle_overlay_i, &quit_i],
            )?;

            let tray_icon = app
                .default_window_icon()
                .cloned()
                .expect("default window icon must be bundled");

            TrayIconBuilder::new()
                .icon(tray_icon)
                .tooltip("AyahFloat — Quran Subtitle Overlay")
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_controls(tray.app_handle());
                    }
                })
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open_controls" => toggle_controls(app),
                    "toggle_lock" => {
                        let current = app.state::<AppState>().is_locked.load(Ordering::SeqCst);
                        let _ = set_click_through_lock(app, !current);
                    }
                    "toggle_overlay" => toggle_overlay_visibility(app),
                    "quit" => {
                        let state = app.state::<AppState>();
                        let pipeline_arc = state.pipeline.clone();
                        let sm_arc = state.state_machine.clone();
                        if let Ok(mut pipeline) = pipeline_arc.lock() {
                            pipeline.stop(app, &sm_arc);
                        }
                        app.exit(0);
                    }
                    _ => {}
                })
                .build(app)?;

            // Global shortcut: Ctrl+Shift+L to toggle click-through lock
            let lock_shortcut =
                Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyL);
            app.global_shortcut().on_shortcut(
                lock_shortcut,
                move |app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        let current = app.state::<AppState>().is_locked.load(Ordering::SeqCst);
                        let _ = set_click_through_lock(app, !current);
                    }
                },
            )?;

            if let Err(e) = handle.global_shortcut().register(lock_shortcut) {
                eprintln!("Warning: could not register global shortcut Ctrl+Shift+L: {e}");
            }

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running AyahFloat");
}
