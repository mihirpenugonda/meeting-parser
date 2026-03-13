import { useState, useEffect, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { convertFileSrc } from "@tauri-apps/api/core";
import "./App.css";

interface Participant {
  name: string;
  isYou: boolean;
  isHost: boolean;
  isPresenting: boolean;
  isMuted: boolean;
  source?: string;
}

interface MeetingState {
  detected: boolean;
  platform?: string;
  windowTitle?: string;
  url?: string;
  meetingCode?: string;
  meetingTitle?: string;
  participants: Participant[];
  participantCount: number;
  micMuted?: boolean;
  micButtonLabel?: string;
  cameraMuted?: boolean;
  cameraButtonLabel?: string;
  screenShareActive?: boolean;
  captionsAvailable?: boolean;
  captionsOn?: boolean;
  presentationActive?: boolean;
  presenterName?: string;
  userEmail?: string;
  participantsPanelOpen?: boolean;
  error?: string;
}

interface MeetingEvent {
  type: string;
  timestamp: number;
  participant?: string;
  detail?: string;
}

interface PollResult {
  state: MeetingState;
  events: MeetingEvent[];
}

interface ScreenshotResult {
  path?: string;
  width?: number;
  height?: number;
  error?: string;
}

interface ScreenshotEvent {
  path: string;
  width: number;
  height: number;
  timestamp: number;
  index: number;
}

interface PermissionStatus {
  granted: boolean;
}

const EVENT_ICONS: Record<string, string> = {
  meeting_started: ">>",
  meeting_ended: "<<",
  participant_joined: "+",
  participant_left: "-",
  participant_muted: "M",
  participant_unmuted: "U",
  participant_presenting: "P",
  participant_stopped_presenting: "p",
  mic_muted: "M",
  mic_unmuted: "U",
  camera_off: "V",
  camera_on: "v",
  screen_share_started: "S",
  screen_share_stopped: "s",
  presentation_started: "P",
  presentation_ended: "p",
  captions_on: "C",
  captions_off: "c",
};

const EVENT_LABELS: Record<string, string> = {
  meeting_started: "Meeting started",
  meeting_ended: "Meeting ended",
  participant_joined: "Joined",
  participant_left: "Left",
  participant_muted: "Muted",
  participant_unmuted: "Unmuted",
  participant_presenting: "Started presenting",
  participant_stopped_presenting: "Stopped presenting",
  mic_muted: "You muted mic",
  mic_unmuted: "You unmuted mic",
  camera_off: "You turned camera off",
  camera_on: "You turned camera on",
  screen_share_started: "Screen share started",
  screen_share_stopped: "Screen share stopped",
  presentation_started: "Presentation started",
  presentation_ended: "Presentation ended",
  captions_on: "Captions turned on",
  captions_off: "Captions turned off",
};

function formatTime(ts: number): string {
  return new Date(ts).toLocaleTimeString();
}

function App() {
  const [permission, setPermission] = useState<boolean | null>(null);
  const [meeting, setMeeting] = useState<MeetingState | null>(null);
  const [events, setEvents] = useState<MeetingEvent[]>([]);
  const [polling, setPolling] = useState(false);
  const [lastPoll, setLastPoll] = useState<string>("");
  const [screenshotting, setScreenshotting] = useState(false);
  const [lastScreenshot, setLastScreenshot] = useState<string | null>(null);
  const [screenshotCount, setScreenshotCount] = useState(0);
  const [screenshotInterval, setScreenshotInterval] = useState(5);
  const intervalRef = useRef<ReturnType<typeof setInterval> | null>(null);
  const eventLogRef = useRef<HTMLDivElement>(null);

  const checkPermission = async () => {
    const status = await invoke<PermissionStatus>("check_permission");
    setPermission(status.granted);
    return status.granted;
  };

  const requestPermission = async () => {
    const status = await invoke<PermissionStatus>("request_permission");
    setPermission(status.granted);
  };

  const pollMeeting = async () => {
    try {
      const result = await invoke<PollResult>("scrape_meet");
      setMeeting(result.state);
      if (result.events.length > 0) {
        setEvents((prev) => [...prev, ...result.events].slice(-200));
      }
      setLastPoll(new Date().toLocaleTimeString());
    } catch (e) {
      console.error("Poll failed:", e);
    }
  };

  const startPolling = () => {
    if (intervalRef.current) return;
    pollMeeting();
    intervalRef.current = setInterval(pollMeeting, 1000);
    setPolling(true);
  };

  const stopPolling = () => {
    if (intervalRef.current) clearInterval(intervalRef.current);
    intervalRef.current = null;
    setPolling(false);
  };

  const clearEvents = () => setEvents([]);

  const takeScreenshot = async () => {
    try {
      const result = await invoke<ScreenshotResult>("capture_screenshot");
      if (result.path) {
        setLastScreenshot(result.path);
        setScreenshotCount((c) => c + 1);
      }
    } catch (e) {
      console.error("Screenshot failed:", e);
    }
  };

  const startScreenshots = async () => {
    try {
      const outputDir = "/tmp/meet_screenshots";
      await invoke("start_screenshot_interval", {
        intervalSecs: screenshotInterval,
        outputDir,
      });
      setScreenshotting(true);
    } catch (e) {
      console.error("Start screenshots failed:", e);
    }
  };

  const stopScreenshots = async () => {
    try {
      await invoke("stop_screenshot_interval");
      setScreenshotting(false);
    } catch (e) {
      console.error("Stop screenshots failed:", e);
    }
  };

  useEffect(() => {
    const unlisten = listen<ScreenshotEvent>("screenshot-captured", (event) => {
      setLastScreenshot(event.payload.path);
      setScreenshotCount(event.payload.index + 1);
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    checkPermission();
    return () => {
      if (intervalRef.current) clearInterval(intervalRef.current);
    };
  }, []);

  useEffect(() => {
    if (permission && !polling) {
      startPolling();
    }
  }, [permission]);

  // Auto-scroll event log
  useEffect(() => {
    if (eventLogRef.current) {
      eventLogRef.current.scrollTop = eventLogRef.current.scrollHeight;
    }
  }, [events]);

  return (
    <div className="app">
      <h1>Meet Detector</h1>

      <div className="status-bar">
        <span className={`dot ${permission ? "green" : "red"}`} />
        <span>
          Accessibility:{" "}
          {permission === null
            ? "checking..."
            : permission
            ? "granted"
            : "denied"}
        </span>
        {!permission && permission !== null && (
          <button onClick={requestPermission}>Grant Permission</button>
        )}
      </div>

      <div className="status-bar">
        <span className={`dot ${polling ? "green" : "grey"}`} />
        <span>Polling: {polling ? "active" : "stopped"}</span>
        <button onClick={polling ? stopPolling : startPolling}>
          {polling ? "Stop" : "Start"}
        </button>
        {lastPoll && <span className="timestamp">Last: {lastPoll}</span>}
      </div>

      {meeting?.error && (
        <div className="error-box">{meeting.error}</div>
      )}

      {meeting && !meeting.detected && !meeting.error && (
        <div className="no-meeting">
          <p>No active meeting detected</p>
          <p className="hint">
            Supports Google Meet and Slack Huddles in Chrome, Arc, Edge, Brave, Safari
          </p>
        </div>
      )}

      {meeting?.detected && (
        <div className="meeting-card">
          <div className="meeting-header">
            <div className="meeting-title-row">
              <h2>{meeting.meetingTitle || (meeting.platform === "slack_huddle" ? "Slack Huddle" : "Google Meet Active")}</h2>
              {meeting.platform && (
                <span className={`platform-badge ${meeting.platform}`}>
                  {meeting.platform === "google_meet" ? "Google Meet" : meeting.platform === "slack_huddle" ? "Slack Huddle" : meeting.platform}
                </span>
              )}
            </div>
            {meeting.meetingCode && (
              <span className="meeting-code">{meeting.meetingCode}</span>
            )}
          </div>

          {meeting.url && <div className="url">{meeting.url}</div>}
          {meeting.userEmail && (
            <div className="email">Joined as {meeting.userEmail}</div>
          )}

          <div className="controls-row">
            <div className={`control ${meeting.micMuted ? "off" : "on"}`}>
              {meeting.micMuted ? "Mic OFF" : "Mic ON"}
            </div>
            <div className={`control ${meeting.cameraMuted ? "off" : "on"}`}>
              {meeting.cameraMuted ? "Cam OFF" : "Cam ON"}
            </div>
            {meeting.screenShareActive && (
              <div className="control presenting">Sharing Screen</div>
            )}
            {meeting.captionsOn && (
              <div className="control on">Captions ON</div>
            )}
          </div>

          {meeting.presentationActive && (
            <div className="presentation-banner">
              Presentation: {meeting.presenterName || "Someone is presenting"}
            </div>
          )}

          <div className="participants-section">
            <h3>
              Participants ({meeting.participantCount || meeting.participants.length})
              {meeting.participants.length > 0 && meeting.participants[0]?.source === "videoTile" && (
                <span className="source-hint"> (from video tiles)</span>
              )}
            </h3>
            {meeting.participants.length === 0 ? (
              <p className="hint">No participants detected</p>
            ) : (
              <ul className="participant-list">
                {meeting.participants.map((p, i) => (
                  <li key={i} className="participant">
                    <span className="participant-name">
                      {p.name}
                      {p.isYou && <span className="badge you">You</span>}
                      {p.isHost && <span className="badge host">Host</span>}
                      {p.isPresenting && (
                        <span className="badge presenting">Presenting</span>
                      )}
                    </span>
                    <span className={`mic-status ${p.isMuted ? "muted" : ""}`}>
                      {p.isMuted ? "Muted" : ""}
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </div>
      )}

      {meeting?.detected && (
        <div className="screenshot-section">
          <div className="screenshot-header">
            <h3>Screen Capture</h3>
            <div className="screenshot-controls">
              <button onClick={takeScreenshot}>Snap</button>
              <label className="interval-label">
                Every
                <input
                  type="number"
                  min={1}
                  max={60}
                  value={screenshotInterval}
                  onChange={(e) => setScreenshotInterval(Number(e.target.value))}
                  className="interval-input"
                />
                s
              </label>
              <button onClick={screenshotting ? stopScreenshots : startScreenshots}>
                {screenshotting ? "Stop" : "Auto"}
              </button>
              {screenshotting && (
                <span className="screenshot-badge">{screenshotCount} captured</span>
              )}
            </div>
          </div>
          {lastScreenshot && (
            <div className="screenshot-preview">
              <img
                src={convertFileSrc(lastScreenshot)}
                alt="Meeting screenshot"
                key={lastScreenshot}
              />
              <div className="screenshot-path">{lastScreenshot}</div>
            </div>
          )}
        </div>
      )}

      <div className="event-log-section">
        <div className="event-log-header">
          <h3>Event Log ({events.length})</h3>
          <button onClick={clearEvents}>Clear</button>
        </div>
        <div className="event-log" ref={eventLogRef}>
          {events.length === 0 ? (
            <p className="hint">Events will appear here as meeting state changes...</p>
          ) : (
            events.map((evt, i) => (
              <div
                key={i}
                className={`event-row event-${evt.type.includes("join") || evt.type.includes("start") || evt.type === "mic_unmuted" || evt.type === "camera_on" ? "positive" : evt.type.includes("left") || evt.type.includes("end") || evt.type.includes("stop") ? "negative" : "neutral"}`}
              >
                <span className="event-icon">
                  {EVENT_ICONS[evt.type] || "?"}
                </span>
                <span className="event-time">{formatTime(evt.timestamp)}</span>
                <span className="event-label">
                  {EVENT_LABELS[evt.type] || evt.type}
                </span>
                {evt.participant && (
                  <span className="event-participant">{evt.participant}</span>
                )}
                {evt.detail && (
                  <span className="event-detail">{evt.detail}</span>
                )}
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
}

export default App;
