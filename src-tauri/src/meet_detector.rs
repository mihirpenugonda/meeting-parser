use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;

// =============================================================================
// FFI declarations for Swift bridge
// =============================================================================

extern "C" {
    fn ax_check_accessibility_permission() -> bool;
    fn ax_request_accessibility_permission() -> bool;
    fn ax_find_process(bundle_id: *const c_char) -> i32;
    fn ax_list_browser_pids() -> *mut c_char;
    fn ax_get_window_titles(pid: i32) -> *mut c_char;
    fn ax_scrape_google_meet(pid: i32) -> *mut c_char;
    fn ax_scrape_slack_huddle(pid: i32) -> *mut c_char;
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

// =============================================================================
// Permission helpers
// =============================================================================

pub fn check_accessibility_permission() -> bool {
    unsafe { ax_check_accessibility_permission() }
}

pub fn request_accessibility_permission() -> bool {
    unsafe { ax_request_accessibility_permission() }
}

// =============================================================================
// Process discovery
// =============================================================================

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

fn find_process(bundle_id: &str) -> Option<i32> {
    let c_bid = CString::new(bundle_id).ok()?;
    let pid = unsafe { ax_find_process(c_bid.as_ptr()) };
    if pid >= 0 { Some(pid) } else { None }
}

// =============================================================================
// Data types
// =============================================================================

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
    #[serde(default)]
    pub platform: Option<String>,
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

// =============================================================================
// Platform scraper interface
//
// To add a new platform:
// 1. Create a struct implementing PlatformScraper
// 2. Add the corresponding @_cdecl Swift function in ax_bridge.swift
// 3. Add the FFI declaration in the extern "C" block above
// 4. Register the scraper in MeetDetector::new()
// =============================================================================

trait PlatformScraper: Send + Sync {
    /// Human-readable platform name (e.g., "Google Meet", "Slack Huddle")
    fn name(&self) -> &str;

    /// Bundle IDs of apps that can host this platform
    fn bundle_ids(&self) -> &[&str];

    /// Attempt to scrape meeting state from a process.
    /// Returns Some(state) with detected=true if a meeting is found, None otherwise.
    fn scrape(&self, pid: i32) -> Option<MeetingState>;
}

// =============================================================================
// Google Meet scraper
// =============================================================================

struct GoogleMeetScraper;

impl PlatformScraper for GoogleMeetScraper {
    fn name(&self) -> &str {
        "google_meet"
    }

    fn bundle_ids(&self) -> &[&str] {
        &[
            "com.google.Chrome",
            "company.thebrowser.Browser",
            "com.microsoft.edgemac",
            "com.brave.Browser",
            "com.apple.Safari",
        ]
    }

    fn scrape(&self, pid: i32) -> Option<MeetingState> {
        let json = ffi_string(unsafe { ax_scrape_google_meet(pid) });
        serde_json::from_str::<MeetingState>(&json)
            .ok()
            .filter(|s| s.detected)
    }
}

// =============================================================================
// Slack Huddle scraper
// =============================================================================

struct SlackHuddleScraper;

impl PlatformScraper for SlackHuddleScraper {
    fn name(&self) -> &str {
        "slack_huddle"
    }

    fn bundle_ids(&self) -> &[&str] {
        &[
            "com.google.Chrome",
            "company.thebrowser.Browser",
            "com.microsoft.edgemac",
            "com.brave.Browser",
            "com.tinyspeck.slackmacgap",
        ]
    }

    fn scrape(&self, pid: i32) -> Option<MeetingState> {
        let json = ffi_string(unsafe { ax_scrape_slack_huddle(pid) });
        serde_json::from_str::<MeetingState>(&json)
            .ok()
            .filter(|s| s.detected)
    }
}

// =============================================================================
// State diffing (generates events from state changes)
// =============================================================================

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
        return events;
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

    // Per-participant state changes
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

// =============================================================================
// Meet Detector — coordinator that polls all platform scrapers
// =============================================================================

pub struct MeetDetector {
    last_state: MeetingState,
    scrapers: Vec<Box<dyn PlatformScraper>>,
}

impl MeetDetector {
    pub fn new() -> Self {
        Self {
            last_state: MeetingState::default(),
            scrapers: vec![
                Box::new(GoogleMeetScraper),
                Box::new(SlackHuddleScraper),
                // To add a new platform, just add Box::new(YourScraper) here
            ],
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

        // Try each platform scraper
        for scraper in &self.scrapers {
            for bundle_id in scraper.bundle_ids() {
                let pid = match find_process(bundle_id) {
                    Some(pid) => pid,
                    None => continue,
                };

                if let Some(mut state) = scraper.scrape(pid) {
                    // Tag with platform name if not already set
                    if state.platform.is_none() {
                        state.platform = Some(scraper.name().to_string());
                    }
                    let events = diff_states(&self.last_state, &state);
                    self.last_state = state.clone();
                    return PollResult { state, events };
                }
            }
        }

        // No meeting detected on any platform
        let state = MeetingState::default();
        let events = diff_states(&self.last_state, &state);
        self.last_state = state.clone();
        PollResult { state, events }
    }
}

// =============================================================================
// Screenshot support
// =============================================================================

const BROWSER_BUNDLES: &[&str] = &[
    "com.google.Chrome",
    "company.thebrowser.Browser",
    "com.microsoft.edgemac",
    "com.brave.Browser",
    "com.apple.Safari",
];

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
        let pid = match find_process(bundle_id) {
            Some(pid) => pid,
            None => continue,
        };

        let c_path = CString::new(output_path).unwrap();
        let json = ffi_string(unsafe { ax_capture_meet_screenshot(pid, c_path.as_ptr()) });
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

pub fn capture_window_screenshot(output_path: &str) -> ScreenshotResult {
    for bundle_id in BROWSER_BUNDLES {
        let pid = match find_process(bundle_id) {
            Some(pid) => pid,
            None => continue,
        };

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
