use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;

// FFI declarations for Swift bridge
extern "C" {
    fn ax_check_accessibility_permission() -> bool;
    fn ax_request_accessibility_permission() -> bool;
    fn ax_find_process(bundle_id: *const c_char) -> i32;
    fn ax_list_browser_pids() -> *mut c_char;
    fn ax_get_window_titles(pid: i32) -> *mut c_char;
    fn ax_scrape_google_meet(pid: i32) -> *mut c_char;
    #[allow(dead_code)]
    fn ax_dump_tree(pid: i32, max_depth: i32) -> *mut c_char;
    fn ax_capture_meet_screenshot(pid: i32, output_path: *const c_char) -> *mut c_char;
    fn ax_capture_window_screenshot(pid: i32, output_path: *const c_char) -> *mut c_char;
    fn ax_free_string(ptr: *mut c_char);
}

fn ffi_string(ptr: *mut c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let s = unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned();
    unsafe { ax_free_string(ptr) };
    s
}

pub fn check_accessibility_permission() -> bool {
    unsafe { ax_check_accessibility_permission() }
}

pub fn request_accessibility_permission() -> bool {
    unsafe { ax_request_accessibility_permission() }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct BrowserProcess {
    pub pid: i32,
    #[serde(rename = "bundleId")]
    pub bundle_id: String,
    pub name: String,
}

pub fn list_browser_pids() -> Vec<BrowserProcess> {
    let json = ffi_string(unsafe { ax_list_browser_pids() });
    serde_json::from_str(&json).unwrap_or_default()
}

pub fn get_window_titles(pid: i32) -> Vec<String> {
    let json = ffi_string(unsafe { ax_get_window_titles(pid) });
    serde_json::from_str(&json).unwrap_or_default()
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Participant {
    pub name: String,
    #[serde(rename = "isYou", default)]
    pub is_you: bool,
    #[serde(rename = "isHost", default)]
    pub is_host: bool,
    #[serde(rename = "isPresenting", default)]
    pub is_presenting: bool,
    #[serde(rename = "isMuted", default)]
    pub is_muted: bool,
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct MeetingState {
    pub detected: bool,
    #[serde(rename = "windowTitle", default)]
    pub window_title: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(rename = "meetingCode", default)]
    pub meeting_code: Option<String>,
    #[serde(rename = "meetingTitle", default)]
    pub meeting_title: Option<String>,
    #[serde(default)]
    pub participants: Vec<Participant>,
    #[serde(rename = "participantCount", default)]
    pub participant_count: usize,
    #[serde(rename = "micMuted", default)]
    pub mic_muted: Option<bool>,
    #[serde(rename = "micButtonLabel", default)]
    pub mic_button_label: Option<String>,
    #[serde(rename = "cameraMuted", default)]
    pub camera_muted: Option<bool>,
    #[serde(rename = "cameraButtonLabel", default)]
    pub camera_button_label: Option<String>,
    #[serde(rename = "screenShareActive", default)]
    pub screen_share_active: Option<bool>,
    #[serde(rename = "captionsAvailable", default)]
    pub captions_available: Option<bool>,
    #[serde(rename = "captionsOn", default)]
    pub captions_on: Option<bool>,
    #[serde(rename = "presentationActive", default)]
    pub presentation_active: Option<bool>,
    #[serde(rename = "presenterName", default)]
    pub presenter_name: Option<String>,
    #[serde(rename = "userEmail", default)]
    pub user_email: Option<String>,
    #[serde(rename = "participantsPanelOpen", default)]
    pub participants_panel_open: Option<bool>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct MeetingEvent {
    #[serde(rename = "type")]
    pub event_type: String,
    pub timestamp: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub participant: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Serialize, Clone)]
pub struct PollResult {
    pub state: MeetingState,
    pub events: Vec<MeetingEvent>,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn diff_states(prev: &MeetingState, curr: &MeetingState) -> Vec<MeetingEvent> {
    let mut events = Vec::new();
    let ts = now_ms();

    // Meeting started
    if !prev.detected && curr.detected {
        events.push(MeetingEvent {
            event_type: "meeting_started".into(),
            timestamp: ts,
            participant: None,
            detail: curr.meeting_title.clone().or(curr.meeting_code.clone()),
        });
    }

    // Meeting ended
    if prev.detected && !curr.detected {
        events.push(MeetingEvent {
            event_type: "meeting_ended".into(),
            timestamp: ts,
            participant: None,
            detail: prev.meeting_title.clone().or(prev.meeting_code.clone()),
        });
        return events; // No point diffing further
    }

    if !curr.detected {
        return events;
    }

    // Participant joins/leaves
    let prev_names: HashSet<String> = prev.participants.iter().map(|p| p.name.clone()).collect();
    let curr_names: HashSet<String> = curr.participants.iter().map(|p| p.name.clone()).collect();

    for name in curr_names.difference(&prev_names) {
        events.push(MeetingEvent {
            event_type: "participant_joined".into(),
            timestamp: ts,
            participant: Some(name.clone()),
            detail: None,
        });
    }

    for name in prev_names.difference(&curr_names) {
        events.push(MeetingEvent {
            event_type: "participant_left".into(),
            timestamp: ts,
            participant: Some(name.clone()),
            detail: None,
        });
    }

    // Per-participant state changes (mute, presenting, host)
    for curr_p in &curr.participants {
        if let Some(prev_p) = prev.participants.iter().find(|p| p.name == curr_p.name) {
            if prev_p.is_muted != curr_p.is_muted {
                events.push(MeetingEvent {
                    event_type: if curr_p.is_muted {
                        "participant_muted".into()
                    } else {
                        "participant_unmuted".into()
                    },
                    timestamp: ts,
                    participant: Some(curr_p.name.clone()),
                    detail: None,
                });
            }
            if prev_p.is_presenting != curr_p.is_presenting {
                events.push(MeetingEvent {
                    event_type: if curr_p.is_presenting {
                        "participant_presenting".into()
                    } else {
                        "participant_stopped_presenting".into()
                    },
                    timestamp: ts,
                    participant: Some(curr_p.name.clone()),
                    detail: None,
                });
            }
        }
    }

    // Local mic toggle
    if prev.mic_muted != curr.mic_muted {
        if let Some(muted) = curr.mic_muted {
            events.push(MeetingEvent {
                event_type: if muted {
                    "mic_muted".into()
                } else {
                    "mic_unmuted".into()
                },
                timestamp: ts,
                participant: None,
                detail: None,
            });
        }
    }

    // Local camera toggle
    if prev.camera_muted != curr.camera_muted {
        if let Some(muted) = curr.camera_muted {
            events.push(MeetingEvent {
                event_type: if muted {
                    "camera_off".into()
                } else {
                    "camera_on".into()
                },
                timestamp: ts,
                participant: None,
                detail: None,
            });
        }
    }

    // Screen share toggle
    if prev.screen_share_active != curr.screen_share_active {
        if let Some(active) = curr.screen_share_active {
            events.push(MeetingEvent {
                event_type: if active {
                    "screen_share_started".into()
                } else {
                    "screen_share_stopped".into()
                },
                timestamp: ts,
                participant: None,
                detail: None,
            });
        }
    }

    // Presentation toggle
    if prev.presentation_active != curr.presentation_active {
        match curr.presentation_active {
            Some(true) => {
                events.push(MeetingEvent {
                    event_type: "presentation_started".into(),
                    timestamp: ts,
                    participant: None,
                    detail: curr.presenter_name.clone(),
                });
            }
            Some(false) | None => {
                if prev.presentation_active == Some(true) {
                    events.push(MeetingEvent {
                        event_type: "presentation_ended".into(),
                        timestamp: ts,
                        participant: None,
                        detail: prev.presenter_name.clone(),
                    });
                }
            }
        }
    }

    // Captions toggle
    if prev.captions_on != curr.captions_on {
        if let Some(on) = curr.captions_on {
            events.push(MeetingEvent {
                event_type: if on {
                    "captions_on".into()
                } else {
                    "captions_off".into()
                },
                timestamp: ts,
                participant: None,
                detail: None,
            });
        }
    }

    events
}

const BROWSER_BUNDLES: &[&str] = &[
    "com.google.Chrome",
    "company.thebrowser.Browser",
    "com.microsoft.edgemac",
    "com.brave.Browser",
    "com.apple.Safari",
];

pub struct MeetDetector {
    last_state: MeetingState,
}

impl MeetDetector {
    pub fn new() -> Self {
        Self {
            last_state: MeetingState::default(),
        }
    }

    pub fn poll(&mut self) -> PollResult {
        if !check_accessibility_permission() {
            let state = MeetingState {
                error: Some("accessibility_permission_required".to_string()),
                ..Default::default()
            };
            return PollResult {
                state,
                events: vec![],
            };
        }

        // Try each browser
        for bundle_id in BROWSER_BUNDLES {
            let c_bid = CString::new(*bundle_id).unwrap();
            let pid = unsafe { ax_find_process(c_bid.as_ptr()) };
            if pid < 0 {
                continue;
            }

            let json = ffi_string(unsafe { ax_scrape_google_meet(pid) });
            if let Ok(state) = serde_json::from_str::<MeetingState>(&json) {
                if state.detected {
                    let events = diff_states(&self.last_state, &state);
                    self.last_state = state.clone();
                    return PollResult { state, events };
                }
            }
        }

        let state = MeetingState::default();
        let events = diff_states(&self.last_state, &state);
        self.last_state = state.clone();
        PollResult { state, events }
    }
}

// Screenshot support

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct ScreenshotResult {
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub error: Option<String>,
}

pub fn capture_meet_screenshot(output_path: &str) -> ScreenshotResult {
    for bundle_id in BROWSER_BUNDLES {
        let c_bid = CString::new(*bundle_id).unwrap();
        let pid = unsafe { ax_find_process(c_bid.as_ptr()) };
        if pid < 0 {
            continue;
        }

        let c_path = CString::new(output_path).unwrap();
        let json = ffi_string(unsafe { ax_capture_meet_screenshot(pid, c_path.as_ptr()) });
        if let Ok(result) = serde_json::from_str::<ScreenshotResult>(&json) {
            if result.path.is_some() {
                return result;
            }
            // If error is "no_meet_window", try next browser
            if result.error.as_deref() != Some("no_meet_window") {
                return result;
            }
        }
    }

    ScreenshotResult {
        error: Some("no_meet_found".into()),
        ..Default::default()
    }
}

pub fn capture_window_screenshot(output_path: &str) -> ScreenshotResult {
    for bundle_id in BROWSER_BUNDLES {
        let c_bid = CString::new(*bundle_id).unwrap();
        let pid = unsafe { ax_find_process(c_bid.as_ptr()) };
        if pid < 0 {
            continue;
        }

        let c_path = CString::new(output_path).unwrap();
        let json = ffi_string(unsafe { ax_capture_window_screenshot(pid, c_path.as_ptr()) });
        if let Ok(result) = serde_json::from_str::<ScreenshotResult>(&json) {
            if result.path.is_some() {
                return result;
            }
            if result.error.as_deref() != Some("no_meet_window") {
                return result;
            }
        }
    }

    ScreenshotResult {
        error: Some("no_meet_found".into()),
        ..Default::default()
    }
}
