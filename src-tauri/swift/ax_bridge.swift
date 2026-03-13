import Cocoa
import ApplicationServices
import CoreGraphics

// MARK: - JSON Helpers

private func jsonString(_ obj: Any) -> UnsafeMutablePointer<CChar> {
    let data = try! JSONSerialization.data(withJSONObject: obj, options: [])
    let str = String(data: data, encoding: .utf8)!
    return strdup(str)
}

private func jsonStringPretty(_ obj: Any) -> UnsafeMutablePointer<CChar> {
    let data = try! JSONSerialization.data(withJSONObject: obj, options: [.prettyPrinted])
    let str = String(data: data, encoding: .utf8)!
    return strdup(str)
}

// MARK: - Permission Check

@_cdecl("ax_check_accessibility_permission")
public func ax_check_accessibility_permission() -> Bool {
    return AXIsProcessTrusted()
}

@_cdecl("ax_request_accessibility_permission")
public func ax_request_accessibility_permission() -> Bool {
    let opts = [kAXTrustedCheckOptionPrompt.takeUnretainedValue(): true] as CFDictionary
    return AXIsProcessTrustedWithOptions(opts)
}

// MARK: - Process Discovery

@_cdecl("ax_find_process")
public func ax_find_process(_ bundleId: UnsafePointer<CChar>) -> Int32 {
    let bid = String(cString: bundleId)
    let apps = NSWorkspace.shared.runningApplications
    for app in apps {
        if app.bundleIdentifier == bid {
            return Int32(app.processIdentifier)
        }
    }
    return -1
}

@_cdecl("ax_list_browser_pids")
public func ax_list_browser_pids() -> UnsafeMutablePointer<CChar> {
    let browserBundles = [
        "com.google.Chrome",
        "company.thebrowser.Browser",
        "com.microsoft.edgemac",
        "com.brave.Browser",
        "com.apple.Safari",
        "com.tinyspeck.slackmacgap"
    ]
    let apps = NSWorkspace.shared.runningApplications
    var result: [[String: Any]] = []
    for app in apps {
        if let bid = app.bundleIdentifier, browserBundles.contains(bid) {
            result.append([
                "pid": Int(app.processIdentifier),
                "bundleId": bid,
                "name": app.localizedName ?? "Unknown"
            ])
        }
    }
    return jsonString(result)
}

// MARK: - AX Tree Walking

private func axValue(_ element: AXUIElement, _ attr: String) -> Any? {
    var value: AnyObject?
    let err = AXUIElementCopyAttributeValue(element, attr as CFString, &value)
    guard err == .success else { return nil }
    return value
}

private func axStringValue(_ element: AXUIElement, _ attr: String) -> String? {
    guard let val = axValue(element, attr) else { return nil }
    return val as? String
}

private func axChildren(_ element: AXUIElement) -> [AXUIElement] {
    guard let children = axValue(element, kAXChildrenAttribute) as? [AXUIElement] else {
        return []
    }
    return children
}

private func findElementByDomClass(in element: AXUIElement, className: String, depth: Int, maxDepth: Int) -> AXUIElement? {
    if depth > maxDepth { return nil }
    if let domClassList = axValue(element, "AXDOMClassList") as? [String] {
        if domClassList.contains(className) {
            return element
        }
    }
    for child in axChildren(element) {
        if let found = findElementByDomClass(in: child, className: className, depth: depth + 1, maxDepth: maxDepth) {
            return found
        }
    }
    return nil
}

private func serializeElement(_ element: AXUIElement, depth: Int, maxDepth: Int) -> [String: Any]? {
    if depth > maxDepth { return nil }

    var node: [String: Any] = [:]

    if let role = axStringValue(element, kAXRoleAttribute) {
        node["role"] = role
    }
    if let subrole = axStringValue(element, kAXSubroleAttribute) {
        node["subrole"] = subrole
    }
    if let title = axStringValue(element, kAXTitleAttribute) {
        node["title"] = title
    }
    if let desc = axStringValue(element, kAXDescriptionAttribute) {
        node["description"] = desc
    }
    if let value = axStringValue(element, kAXValueAttribute) {
        node["value"] = value
    }
    if let roleDesc = axStringValue(element, kAXRoleDescriptionAttribute) {
        node["roleDescription"] = roleDesc
    }
    if let domId = axStringValue(element, "AXDOMIdentifier") {
        node["domId"] = domId
    }

    let children = axChildren(element)
    if !children.isEmpty && depth < maxDepth {
        var childNodes: [[String: Any]] = []
        for child in children {
            if let childNode = serializeElement(child, depth: depth + 1, maxDepth: maxDepth) {
                childNodes.append(childNode)
            }
        }
        if !childNodes.isEmpty {
            node["children"] = childNodes
        }
    }

    return node
}

// MARK: - Window Title Scanning (Fast, no tree walk)

@_cdecl("ax_get_window_titles")
public func ax_get_window_titles(_ pid: Int32) -> UnsafeMutablePointer<CChar> {
    let appElement = AXUIElementCreateApplication(pid)
    guard let windows = axValue(appElement, kAXWindowsAttribute) as? [AXUIElement] else {
        return jsonString([])
    }
    var titles: [String] = []
    for win in windows {
        if let title = axStringValue(win, kAXTitleAttribute) {
            titles.append(title)
        }
    }
    return jsonString(titles)
}

// MARK: - Google Meet Scraper

private func findWebArea(in element: AXUIElement, titlePrefix: String, depth: Int, maxDepth: Int) -> AXUIElement? {
    if depth > maxDepth { return nil }
    let role = axStringValue(element, kAXRoleAttribute)
    let title = axStringValue(element, kAXTitleAttribute)

    if role == "AXWebArea", let t = title, t.hasPrefix(titlePrefix) {
        return element
    }

    for child in axChildren(element) {
        if let found = findWebArea(in: child, titlePrefix: titlePrefix, depth: depth + 1, maxDepth: maxDepth) {
            return found
        }
    }
    return nil
}

private func findElementByRoleAndDescription(in element: AXUIElement, role: String, descContains: String, depth: Int, maxDepth: Int) -> AXUIElement? {
    if depth > maxDepth { return nil }
    let r = axStringValue(element, kAXRoleAttribute)
    let sr = axStringValue(element, kAXSubroleAttribute)
    let d = axStringValue(element, kAXDescriptionAttribute)

    // Match against role OR subrole (landmarks have role=AXGroup, subrole=AXLandmarkRegion)
    if r == role || sr == role {
        let desc = d ?? ""
        if descContains.isEmpty || desc.contains(descContains) {
            return element
        }
    }

    for child in axChildren(element) {
        if let found = findElementByRoleAndDescription(in: child, role: role, descContains: descContains, depth: depth + 1, maxDepth: maxDepth) {
            return found
        }
    }
    return nil
}

private func findElementsByRoleAndDescription(in element: AXUIElement, role: String, descContains: String, depth: Int, maxDepth: Int) -> [AXUIElement] {
    if depth > maxDepth { return [] }
    var results: [AXUIElement] = []
    let r = axStringValue(element, kAXRoleAttribute)
    let sr = axStringValue(element, kAXSubroleAttribute)
    let d = axStringValue(element, kAXDescriptionAttribute)

    if (r == role || sr == role), let desc = d, desc.contains(descContains) {
        results.append(element)
    }

    for child in axChildren(element) {
        results.append(contentsOf: findElementsByRoleAndDescription(in: child, role: role, descContains: descContains, depth: depth + 1, maxDepth: maxDepth))
    }
    return results
}

private func findElementsByDescription(in element: AXUIElement, descContains: String, depth: Int, maxDepth: Int) -> [AXUIElement] {
    if depth > maxDepth { return [] }
    var results: [AXUIElement] = []
    let d = axStringValue(element, kAXDescriptionAttribute) ?? ""
    if !descContains.isEmpty && d.contains(descContains) {
        results.append(element)
    }
    for child in axChildren(element) {
        results.append(contentsOf: findElementsByDescription(in: child, descContains: descContains, depth: depth + 1, maxDepth: maxDepth))
    }
    return results
}

private func findAddressBar(in element: AXUIElement, depth: Int, maxDepth: Int) -> String? {
    if depth > maxDepth { return nil }
    let role = axStringValue(element, kAXRoleAttribute)
    let desc = axStringValue(element, kAXDescriptionAttribute) ?? ""

    // Chrome/Arc/Edge/Brave: AXTextField with "Address" in description
    if role == "AXTextField" && desc.contains("Address") {
        return axStringValue(element, kAXValueAttribute)
    }

    // Safari: AXWebArea exposes AXURL attribute directly
    if role == "AXWebArea" {
        if let url = axStringValue(element, "AXURL") {
            return url
        }
        // Also try AXDocument attribute
        if let docUrl = axStringValue(element, "AXDocument") {
            return docUrl
        }
    }

    for child in axChildren(element) {
        if let url = findAddressBar(in: child, depth: depth + 1, maxDepth: maxDepth) {
            return url
        }
    }
    return nil
}

private func collectTextValues(in element: AXUIElement, depth: Int, maxDepth: Int) -> [String] {
    if depth > maxDepth { return [] }
    var texts: [String] = []
    let role = axStringValue(element, kAXRoleAttribute)
    if role == "AXStaticText", let val = axStringValue(element, kAXValueAttribute) {
        texts.append(val)
    }
    for child in axChildren(element) {
        texts.append(contentsOf: collectTextValues(in: child, depth: depth + 1, maxDepth: maxDepth))
    }
    return texts
}

private func findButtonByDescription(in element: AXUIElement, descContains: String, depth: Int, maxDepth: Int) -> AXUIElement? {
    if depth > maxDepth { return nil }
    let role = axStringValue(element, kAXRoleAttribute)
    let desc = axStringValue(element, kAXDescriptionAttribute) ?? ""

    if (role == "AXButton" || role == "AXToggle"), desc.lowercased().contains(descContains.lowercased()) {
        return element
    }

    for child in axChildren(element) {
        if let found = findButtonByDescription(in: child, descContains: descContains, depth: depth + 1, maxDepth: maxDepth) {
            return found
        }
    }
    return nil
}

struct ParticipantInfo {
    var name: String
    var isYou: Bool = false
    var isHost: Bool = false
    var isPresenting: Bool = false
    var isMuted: Bool = false
}

private func scrapeParticipants(from listElement: AXUIElement) -> [[String: Any]] {
    let groups = axChildren(listElement)
    var participants: [[String: Any]] = []

    for group in groups {
        let role = axStringValue(group, kAXRoleAttribute)
        guard role == "AXGroup" else { continue }

        let name = axStringValue(group, kAXDescriptionAttribute) ?? "Unknown"
        if name.isEmpty || name == "Unknown" { continue }

        let texts = collectTextValues(in: group, depth: 0, maxDepth: 3)

        var info: [String: Any] = ["name": name]
        info["isYou"] = texts.contains("(You)")
        info["isHost"] = texts.contains("Meeting host")
        info["isPresenting"] = texts.contains("Presentation") || texts.contains { $0.contains("Presenting") }

        // Check for mute indicators
        let muteDesc = axStringValue(group, kAXDescriptionAttribute) ?? ""
        if muteDesc.contains("microphone is off") {
            info["isMuted"] = true
        } else {
            // Check child descriptions
            let children = axChildren(group)
            var muted = false
            for child in children {
                let childDesc = axStringValue(child, kAXDescriptionAttribute) ?? ""
                if childDesc.contains("microphone is off") || childDesc.contains("can't unmute") {
                    muted = true
                    break
                }
            }
            info["isMuted"] = muted
        }

        participants.append(info)
    }

    return participants
}

@_cdecl("ax_scrape_google_meet")
public func ax_scrape_google_meet(_ pid: Int32) -> UnsafeMutablePointer<CChar> {
    let appElement = AXUIElementCreateApplication(pid)

    guard let windows = axValue(appElement, kAXWindowsAttribute) as? [AXUIElement] else {
        return jsonString(["error": "no_windows"])
    }

    // Find window with "Meet -" in title
    var meetWindow: AXUIElement? = nil
    var meetWindowTitle: String = ""
    for win in windows {
        if let title = axStringValue(win, kAXTitleAttribute), title.contains("Meet -") || title.contains("Meet –") {
            meetWindow = win
            meetWindowTitle = title
            break
        }
    }

    guard let window = meetWindow else {
        return jsonString(["detected": false])
    }

    var result: [String: Any] = [
        "detected": true,
        "windowTitle": meetWindowTitle
    ]

    // Get URL from address bar
    if let url = findAddressBar(in: window, depth: 0, maxDepth: 8) {
        result["url"] = url
        // Extract meeting code from URL
        if let range = url.range(of: #"meet\.google\.com/([a-z]{3}-[a-z]{4}-[a-z]{3})"#, options: .regularExpression) {
            let match = String(url[range])
            let code = match.replacingOccurrences(of: "meet.google.com/", with: "")
            result["meetingCode"] = code
        }
    }

    // Find AXWebArea for the Meet tab
    let webArea = findWebArea(in: window, titlePrefix: "Meet", depth: 0, maxDepth: 10)

    let searchRoot = webArea ?? window

    // Extract meeting title from the title element (class "u6vdEc")
    // For calendar meetings this shows "15 Min Meeting between X and Y"
    // For ad-hoc meetings this shows the meeting code
    if let titleElement = findElementByDomClass(in: searchRoot, className: "u6vdEc", depth: 0, maxDepth: 25) {
        let titleTexts = collectTextValues(in: titleElement, depth: 0, maxDepth: 3)
        if let meetTitle = titleTexts.first, !meetTitle.isEmpty {
            result["meetingTitle"] = meetTitle
        }
    }

    // Also try the heading near the call controls (backup)
    if result["meetingTitle"] == nil {
        if let leftPanel = findElementByRoleAndDescription(in: searchRoot, role: "AXLandmarkComplementary", descContains: "Left side panel", depth: 0, maxDepth: 20) {
            let headingTexts = collectTextValues(in: leftPanel, depth: 0, maxDepth: 5)
            if let headingTitle = headingTexts.first, !headingTitle.isEmpty {
                result["meetingTitle"] = headingTitle
            }
        }
    }

    // Scrape participants from "In call" region -> "Participants" list (People panel)
    var participants: [[String: Any]] = []
    if let inCallRegion = findElementByRoleAndDescription(in: searchRoot, role: "AXLandmarkRegion", descContains: "In call", depth: 0, maxDepth: 20) {
        if let participantList = findElementByRoleAndDescription(in: inCallRegion, role: "AXList", descContains: "Participants", depth: 0, maxDepth: 5) {
            participants = scrapeParticipants(from: participantList)
        }
    }

    // Fallback: try participant list directly
    if participants.isEmpty {
        if let participantList = findElementByRoleAndDescription(in: searchRoot, role: "AXList", descContains: "Participants", depth: 0, maxDepth: 25) {
            participants = scrapeParticipants(from: participantList)
        }
    }

    // Fallback: extract names from video tiles in AXLandmarkMain
    // Each tile has an AXStaticText with the participant's full name deep inside
    if participants.isEmpty {
        if let mainRegion = findElementByRoleAndDescription(in: searchRoot, role: "AXLandmarkMain", descContains: "", depth: 0, maxDepth: 25) {
            let tileNames = collectTextValues(in: mainRegion, depth: 0, maxDepth: 15)
            for name in tileNames {
                // Filter out non-name text (empty, very short, or UI labels)
                let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
                if trimmed.isEmpty || trimmed.count < 2 { continue }
                // Skip known UI text patterns
                if trimmed.lowercased().contains("you have joined") { continue }
                if trimmed.lowercased().contains("your camera") { continue }
                if trimmed.lowercased().contains("your microphone") { continue }

                participants.append([
                    "name": trimmed,
                    "isYou": false,
                    "isHost": false,
                    "isPresenting": false,
                    "isMuted": false,
                    "source": "videoTile"
                ])
            }
        }
    }

    result["participants"] = participants
    result["participantCount"] = participants.count

    // Scrape mic/camera state from "Call controls"
    // Buttons are ~4 levels deep inside the landmark; use maxDepth: 10 to be safe
    if let callControls = findElementByRoleAndDescription(in: searchRoot, role: "AXLandmarkRegion", descContains: "Call controls", depth: 0, maxDepth: 20) {
        // Mic
        if let micBtn = findButtonByDescription(in: callControls, descContains: "microphone", depth: 0, maxDepth: 10) {
            let micDesc = axStringValue(micBtn, kAXDescriptionAttribute) ?? ""
            result["micMuted"] = micDesc.lowercased().contains("turn on")
            result["micButtonLabel"] = micDesc
        }

        // Camera
        if let camBtn = findButtonByDescription(in: callControls, descContains: "camera", depth: 0, maxDepth: 10) {
            let camDesc = axStringValue(camBtn, kAXDescriptionAttribute) ?? ""
            result["cameraMuted"] = camDesc.lowercased().contains("turn on")
            result["cameraButtonLabel"] = camDesc
        }

        // Screen share — can be inside call controls or a sibling
        if let shareBtn = findButtonByDescription(in: callControls, descContains: "share screen", depth: 0, maxDepth: 10) {
            let shareDesc = axStringValue(shareBtn, kAXDescriptionAttribute) ?? ""
            result["screenShareActive"] = shareDesc.lowercased().contains("stop")
        }
    }

    // Captions button may be outside call controls landmark, search from web area
    if let captionsBtn = findButtonByDescription(in: searchRoot, descContains: "captions", depth: 0, maxDepth: 25) {
        let captionsDesc = axStringValue(captionsBtn, kAXDescriptionAttribute) ?? ""
        result["captionsAvailable"] = true
        result["captionsOn"] = captionsDesc.lowercased().contains("turn off")
    }

    // Fallback: parse status announcement text for mic/cam state
    // This works even without People panel - e.g. "Your camera is on. Your microphone is on."
    if result["micMuted"] == nil || result["cameraMuted"] == nil {
        let statusTexts = collectTextValues(in: searchRoot, depth: 0, maxDepth: 15)
        for text in statusTexts {
            let lower = text.lowercased()
            if lower.contains("your microphone is") || lower.contains("your camera is") {
                if result["micMuted"] == nil {
                    if lower.contains("your microphone is off") || lower.contains("your microphone is muted") {
                        result["micMuted"] = true
                    } else if lower.contains("your microphone is on") {
                        result["micMuted"] = false
                    }
                }
                if result["cameraMuted"] == nil {
                    if lower.contains("your camera is off") {
                        result["cameraMuted"] = true
                    } else if lower.contains("your camera is on") {
                        result["cameraMuted"] = false
                    }
                }
            }
            // Also extract email from "Joined as xxx@xxx"
            if lower.contains("joined as ") {
                let parts = text.components(separatedBy: "Joined as ")
                if parts.count > 1 {
                    result["userEmail"] = parts[1].trimmingCharacters(in: .whitespaces)
                }
            }
        }
    }

    // Check if anyone is presenting
    if let presentRegion = findElementByRoleAndDescription(in: searchRoot, role: "AXLandmarkRegion", descContains: "Presentation", depth: 0, maxDepth: 20) {
        result["presentationActive"] = true
        if let heading = findElementByRoleAndDescription(in: presentRegion, role: "AXHeading", descContains: "", depth: 0, maxDepth: 5) {
            if let presenterTitle = axStringValue(heading, kAXTitleAttribute) {
                result["presenterName"] = presenterTitle
            }
        }
    }

    // Extract participant count from the "People" popup button (if panel is open)
    // and also note that without People panel, participants list will be empty
    if participants.isEmpty {
        result["participantsPanelOpen"] = false
    } else {
        result["participantsPanelOpen"] = true
    }

    return jsonStringPretty(result)
}

// MARK: - Slack Huddle Scraper

private func scrapeSlackHuddleWindow(_ window: AXUIElement, windowTitle: String) -> UnsafeMutablePointer<CChar> {
    var result: [String: Any] = [
        "detected": true,
        "platform": "slack_huddle",
        "windowTitle": windowTitle
    ]

    // Extract huddle title
    // Chrome often splits "Huddle with satyam" into two AXStaticText nodes:
    // "Huddle with" and "satyam". We need to detect this and concatenate.

    // Approach 1: find title span directly by DOM class
    if let titleElem = findElementByDomClass(in: window, className: "p-huddle_window_titlebar__title", depth: 0, maxDepth: 30) {
        if let titleText = axStringValue(titleElem, kAXValueAttribute), !titleText.isEmpty {
            result["meetingTitle"] = titleText
        } else if let titleText = axStringValue(titleElem, kAXTitleAttribute), !titleText.isEmpty {
            result["meetingTitle"] = titleText
        } else {
            // Collect all child text and join — handles split text nodes
            let texts = collectTextValues(in: titleElem, depth: 0, maxDepth: 5)
            let joined = texts.joined(separator: " ").trimmingCharacters(in: .whitespaces)
            if !joined.isEmpty {
                result["meetingTitle"] = joined
            }
        }
    }

    // Approach 2: search toolbar, handle split text nodes
    if result["meetingTitle"] == nil || (result["meetingTitle"] as? String) == "Huddle with" || (result["meetingTitle"] as? String) == "Huddle in" {
        for role in ["AXToolbar", "AXGroup"] {
            if let titleBar = findElementByRoleAndDescription(in: window, role: role, descContains: "Huddle window actions", depth: 0, maxDepth: 30) {
                let texts = collectTextValues(in: titleBar, depth: 0, maxDepth: 8)
                // First try: find a single text with the full title
                for text in texts {
                    if text.hasPrefix("Huddle with ") || text.hasPrefix("Huddle in ") {
                        result["meetingTitle"] = text
                        break
                    }
                }
                // Second try: if we found split text "Huddle with" + "name", concatenate
                if result["meetingTitle"] == nil || (result["meetingTitle"] as? String) == "Huddle with" || (result["meetingTitle"] as? String) == "Huddle in" {
                    for (i, text) in texts.enumerated() {
                        if (text == "Huddle with" || text == "Huddle in") && i + 1 < texts.count {
                            let name = texts[i + 1].trimmingCharacters(in: .whitespaces)
                            if !name.isEmpty && name != "Change view" {
                                result["meetingTitle"] = text + " " + name
                                break
                            }
                        }
                    }
                }
                if let title = result["meetingTitle"] as? String, title.hasPrefix("Huddle") && title.count > 12 {
                    break
                }
            }
        }
    }

    // Extract participants from Gallery grid
    // Grid cells have aria-label="View X's profile" → AX description
    // Filter out: pending/invited users (DOM ID contains "_pending") and duplicates
    var participants: [[String: Any]] = []
    var seenNames = Set<String>()
    let profileElements = findElementsByDescription(in: window, descContains: "'s profile", depth: 0, maxDepth: 35)
    for elem in profileElements {
        let desc = axStringValue(elem, kAXDescriptionAttribute) ?? ""

        // Skip pending/invited users — their DOM ID ends with "_pending"
        if let domId = axStringValue(elem, "AXDOMIdentifier") {
            if domId.contains("_pending") {
                continue
            }
        }

        // Extract name from "View X's profile"
        if desc.hasPrefix("View ") && desc.hasSuffix("'s profile") {
            let name = String(desc.dropFirst(5).dropLast(10))
            if !name.isEmpty && !seenNames.contains(name) {
                seenNames.insert(name)
                participants.append([
                    "name": name,
                    "isYou": false,
                    "isHost": false,
                    "isPresenting": false,
                    "isMuted": false,
                    "source": "huddleGrid"
                ])
            }
        }
    }

    result["participants"] = participants
    result["participantCount"] = participants.count

    // Scrape controls from "Huddles actions" toolbar
    // Mic: "Mute microphone" = mic ON, "Unmute microphone" = mic OFF
    if let micBtn = findButtonByDescription(in: window, descContains: "microphone", depth: 0, maxDepth: 35) {
        let micDesc = axStringValue(micBtn, kAXDescriptionAttribute) ?? ""
        result["micMuted"] = micDesc.lowercased().contains("unmute")
        result["micButtonLabel"] = micDesc
    }

    // Camera: "Turn on camera" = cam OFF, "Turn off camera" = cam ON
    if let camBtn = findButtonByDescription(in: window, descContains: "camera", depth: 0, maxDepth: 35) {
        let camDesc = axStringValue(camBtn, kAXDescriptionAttribute) ?? ""
        // Skip "Video settings" or other camera-related but non-toggle buttons
        if camDesc.lowercased().contains("turn on") || camDesc.lowercased().contains("turn off") {
            result["cameraMuted"] = camDesc.lowercased().contains("turn on")
            result["cameraButtonLabel"] = camDesc
        }
    }

    // Screen share: "Share your screen" with aria-pressed state
    if let shareBtn = findButtonByDescription(in: window, descContains: "Share your screen", depth: 0, maxDepth: 35) {
        let pressed = axStringValue(shareBtn, kAXValueAttribute) ?? "0"
        result["screenShareActive"] = (pressed == "1" || pressed == "true")
    }
    // Also check for "Stop sharing" as alternative
    if result["screenShareActive"] == nil {
        if let stopBtn = findButtonByDescription(in: window, descContains: "Stop sharing", depth: 0, maxDepth: 35) {
            result["screenShareActive"] = true
        }
    }

    // Detect lounge/status messages
    let statusTexts = collectTextValues(in: window, depth: 0, maxDepth: 35)
    for text in statusTexts {
        if text.contains("the only one in this huddle") {
            // Only participant is the user
            // If we have 1 participant in the list, mark them as "you"
            if var parts = result["participants"] as? [[String: Any]], parts.count == 1 {
                parts[0]["isYou"] = true
                result["participants"] = parts
            }
        }
    }

    return jsonStringPretty(result)
}

@_cdecl("ax_scrape_slack_huddle")
public func ax_scrape_slack_huddle(_ pid: Int32) -> UnsafeMutablePointer<CChar> {
    let appElement = AXUIElementCreateApplication(pid)

    guard let windows = axValue(appElement, kAXWindowsAttribute) as? [AXUIElement] else {
        return jsonString(["detected": false])
    }

    // For browsers: only deep-search windows with "Slack" or "Huddle" in title
    // For native Slack: search all windows
    let isNativeSlack = NSRunningApplication(processIdentifier: pid)?.bundleIdentifier == "com.tinyspeck.slackmacgap"

    for win in windows {
        let title = axStringValue(win, kAXTitleAttribute) ?? ""
        let titleLower = title.lowercased()

        // Skip non-Slack windows in browsers for efficiency
        if !isNativeSlack && !titleLower.contains("slack") && !titleLower.contains("huddle") {
            continue
        }

        // Look for the definitive huddle indicator: "Leave Huddle" button
        if let _ = findButtonByDescription(in: win, descContains: "Leave Huddle", depth: 0, maxDepth: 35) {
            return scrapeSlackHuddleWindow(win, windowTitle: title)
        }
    }

    return jsonString(["detected": false])
}

// MARK: - Full AX Tree Dump (Debug)

@_cdecl("ax_dump_tree")
public func ax_dump_tree(_ pid: Int32, _ maxDepth: Int32) -> UnsafeMutablePointer<CChar> {
    let appElement = AXUIElementCreateApplication(pid)
    let tree = serializeElement(appElement, depth: 0, maxDepth: Int(maxDepth)) ?? [:]
    return jsonStringPretty(tree)
}

// MARK: - Window Screenshot

private func getWindowId(pid: Int32, title: String) -> CGWindowID? {
    // Use CGWindowListCopyWindowInfo to find window by PID and title
    guard let windowList = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] else {
        return nil
    }

    for info in windowList {
        guard let ownerPid = info[kCGWindowOwnerPID as String] as? Int32,
              ownerPid == pid,
              let windowId = info[kCGWindowNumber as String] as? CGWindowID else {
            continue
        }
        // Match by title if available
        if let windowName = info[kCGWindowName as String] as? String {
            if windowName.contains("Meet -") || windowName.contains("Meet –") {
                return windowId
            }
        }
    }

    // Fallback: return first window of this PID
    for info in windowList {
        guard let ownerPid = info[kCGWindowOwnerPID as String] as? Int32,
              ownerPid == pid,
              let windowId = info[kCGWindowNumber as String] as? CGWindowID else {
            continue
        }
        return windowId
    }

    return nil
}

private func getElementFrame(_ element: AXUIElement) -> CGRect? {
    var posValue: AnyObject?
    var sizeValue: AnyObject?

    guard AXUIElementCopyAttributeValue(element, kAXPositionAttribute as CFString, &posValue) == .success,
          AXUIElementCopyAttributeValue(element, kAXSizeAttribute as CFString, &sizeValue) == .success else {
        return nil
    }

    var point = CGPoint.zero
    var size = CGSize.zero

    guard AXValueGetValue(posValue as! AXValue, .cgPoint, &point),
          AXValueGetValue(sizeValue as! AXValue, .cgSize, &size) else {
        return nil
    }

    return CGRect(origin: point, size: size)
}

private func findMainContentArea(in element: AXUIElement, depth: Int, maxDepth: Int) -> AXUIElement? {
    if depth > maxDepth { return nil }
    let role = axStringValue(element, kAXRoleAttribute)
    let subrole = axStringValue(element, kAXSubroleAttribute)

    // The main presentation/video area is AXGroup with subrole AXLandmarkMain
    if role == "AXGroup" && subrole == "AXLandmarkMain" {
        return element
    }

    for child in axChildren(element) {
        if let found = findMainContentArea(in: child, depth: depth + 1, maxDepth: maxDepth) {
            return found
        }
    }
    return nil
}

/// Captures a screenshot of the Meet window's main content area (presentation/video grid).
/// Returns the file path where the PNG was saved, or an error message.
@_cdecl("ax_capture_meet_screenshot")
public func ax_capture_meet_screenshot(_ pid: Int32, _ outputPath: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar> {
    let outPath = String(cString: outputPath)
    let appElement = AXUIElementCreateApplication(pid)

    guard let windows = axValue(appElement, kAXWindowsAttribute) as? [AXUIElement] else {
        return strdup("{\"error\":\"no_windows\"}")
    }

    // Find Meet window
    var meetWindow: AXUIElement? = nil
    for win in windows {
        if let title = axStringValue(win, kAXTitleAttribute),
           title.contains("Meet -") || title.contains("Meet –") {
            meetWindow = win
            break
        }
    }

    guard let window = meetWindow else {
        return strdup("{\"error\":\"no_meet_window\"}")
    }

    // Get window ID for CGWindowListCreateImage
    guard let windowId = getWindowId(pid: pid, title: "") else {
        return strdup("{\"error\":\"no_window_id\"}")
    }

    // Get window frame
    guard let windowFrame = getElementFrame(window) else {
        return strdup("{\"error\":\"no_window_frame\"}")
    }

    // Try to find the main content area (presentation/video grid) for cropping
    var captureRect = windowFrame
    let webArea = findWebArea(in: window, titlePrefix: "Meet", depth: 0, maxDepth: 10)
    if let searchRoot = webArea {
        if let mainArea = findMainContentArea(in: searchRoot, depth: 0, maxDepth: 20) {
            if let mainFrame = getElementFrame(mainArea) {
                captureRect = mainFrame
            }
        }
    }

    // Capture the window using CGWindowListCreateImage
    // Use the window-specific capture to avoid capturing overlapping windows
    guard let cgImage = CGWindowListCreateImage(
        captureRect,
        .optionIncludingWindow,
        windowId,
        [.boundsIgnoreFraming, .nominalResolution]
    ) else {
        return strdup("{\"error\":\"screenshot_failed\"}")
    }

    // Save as PNG
    let url = URL(fileURLWithPath: outPath)
    guard let dest = CGImageDestinationCreateWithURL(url as CFURL, "public.png" as CFString, 1, nil) else {
        return strdup("{\"error\":\"create_destination_failed\"}")
    }

    CGImageDestinationAddImage(dest, cgImage, nil)

    if CGImageDestinationFinalize(dest) {
        let result: [String: Any] = [
            "path": outPath,
            "width": cgImage.width,
            "height": cgImage.height,
            "captureRect": [
                "x": captureRect.origin.x,
                "y": captureRect.origin.y,
                "width": captureRect.size.width,
                "height": captureRect.size.height
            ]
        ]
        return jsonStringPretty(result)
    } else {
        return strdup("{\"error\":\"save_failed\"}")
    }
}

/// Captures screenshot of the full Meet window
@_cdecl("ax_capture_window_screenshot")
public func ax_capture_window_screenshot(_ pid: Int32, _ outputPath: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar> {
    let outPath = String(cString: outputPath)
    let appElement = AXUIElementCreateApplication(pid)

    guard let windows = axValue(appElement, kAXWindowsAttribute) as? [AXUIElement] else {
        return strdup("{\"error\":\"no_windows\"}")
    }

    var meetWindow: AXUIElement? = nil
    for win in windows {
        if let title = axStringValue(win, kAXTitleAttribute),
           title.contains("Meet -") || title.contains("Meet –") {
            meetWindow = win
            break
        }
    }

    guard let window = meetWindow else {
        return strdup("{\"error\":\"no_meet_window\"}")
    }

    guard let windowId = getWindowId(pid: pid, title: "") else {
        return strdup("{\"error\":\"no_window_id\"}")
    }

    // Capture entire window
    guard let cgImage = CGWindowListCreateImage(
        .null,
        .optionIncludingWindow,
        windowId,
        [.boundsIgnoreFraming, .nominalResolution]
    ) else {
        return strdup("{\"error\":\"screenshot_failed\"}")
    }

    let url = URL(fileURLWithPath: outPath)
    guard let dest = CGImageDestinationCreateWithURL(url as CFURL, "public.png" as CFString, 1, nil) else {
        return strdup("{\"error\":\"create_destination_failed\"}")
    }

    CGImageDestinationAddImage(dest, cgImage, nil)

    if CGImageDestinationFinalize(dest) {
        let result: [String: Any] = [
            "path": outPath,
            "width": cgImage.width,
            "height": cgImage.height
        ]
        return jsonStringPretty(result)
    } else {
        return strdup("{\"error\":\"save_failed\"}")
    }
}

// MARK: - Memory Management

@_cdecl("ax_free_string")
public func ax_free_string(_ ptr: UnsafeMutablePointer<CChar>) {
    free(ptr)
}
