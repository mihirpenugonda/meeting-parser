mod meet_detector;

use meet_detector::MeetDetector;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};

struct AppState {
    detector: Mutex<MeetDetector>,
    screenshot_running: Arc<AtomicBool>,
}

#[derive(Serialize)]
struct PermissionStatus {
    granted: bool,
}

#[tauri::command]
fn check_permission() -> PermissionStatus {
    PermissionStatus {
        granted: meet_detector::check_accessibility_permission(),
    }
}

#[tauri::command]
fn request_permission() -> PermissionStatus {
    PermissionStatus {
        granted: meet_detector::request_accessibility_permission(),
    }
}

#[tauri::command]
fn get_browser_pids() -> Vec<meet_detector::BrowserProcess> {
    meet_detector::list_browser_pids()
}

#[tauri::command]
fn scrape_meet(state: State<AppState>) -> meet_detector::PollResult {
    let mut detector = state.detector.lock().unwrap();
    detector.poll()
}

#[tauri::command]
fn get_window_titles(pid: i32) -> Vec<String> {
    meet_detector::get_window_titles(pid)
}

#[tauri::command]
fn capture_screenshot() -> meet_detector::ScreenshotResult {
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let path = format!("/tmp/meet_screenshot_{}.png", timestamp);
    meet_detector::capture_meet_screenshot(&path)
}

#[tauri::command]
fn capture_window() -> meet_detector::ScreenshotResult {
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let path = format!("/tmp/meet_window_{}.png", timestamp);
    meet_detector::capture_window_screenshot(&path)
}

#[derive(Clone, Serialize)]
struct ScreenshotEvent {
    path: String,
    width: u32,
    height: u32,
    timestamp: u64,
    index: u32,
}

#[tauri::command]
fn start_screenshot_interval(
    app: AppHandle,
    state: State<AppState>,
    interval_secs: u64,
    output_dir: String,
) -> Result<String, String> {
    if state.screenshot_running.load(Ordering::Relaxed) {
        return Err("Already running".into());
    }
    state.screenshot_running.store(true, Ordering::Relaxed);

    let running = Arc::clone(&state.screenshot_running);

    std::thread::spawn(move || {
        let mut index: u32 = 0;
        let _ = std::fs::create_dir_all(&output_dir);

        while running.load(Ordering::Relaxed) {
            let path = format!("{}/meet_{:04}.png", output_dir, index);
            let result = meet_detector::capture_meet_screenshot(&path);

            if let Some(ref p) = result.path {
                let ts = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64;
                let _ = app.emit(
                    "screenshot-captured",
                    ScreenshotEvent {
                        path: p.clone(),
                        width: result.width.unwrap_or(0),
                        height: result.height.unwrap_or(0),
                        timestamp: ts,
                        index,
                    },
                );
                index += 1;
            }

            std::thread::sleep(Duration::from_secs(interval_secs));
        }
    });

    Ok("started".into())
}

#[tauri::command]
fn stop_screenshot_interval(state: State<AppState>) -> String {
    state.screenshot_running.store(false, Ordering::Relaxed);
    "stopped".into()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState {
            detector: Mutex::new(MeetDetector::new()),
            screenshot_running: Arc::new(AtomicBool::new(false)),
        })
        .invoke_handler(tauri::generate_handler![
            check_permission,
            request_permission,
            get_browser_pids,
            scrape_meet,
            get_window_titles,
            capture_screenshot,
            capture_window,
            start_screenshot_interval,
            stop_screenshot_interval,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
