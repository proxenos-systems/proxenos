// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// approval-spike-windows — the gortyn/6.0 spike's instrument for G1 (which
// display the sheet lands on, whether it takes focus) and G4 (whether a kill
// dismisses it). It polls the on-screen window list and prints one JSON line
// per change: a window appearing or vanishing (owner, pid, layer, bounds, the
// display holding its centre) and the frontmost application changing. Owner
// names and bounds need no Screen Recording permission; window titles do, and
// are recorded only if granted.
//
//   approval-spike-windows <seconds>

import AppKit
import CoreGraphics
import Foundation

setvbuf(stdout, nil, _IOLBF, 0)
let seconds = Double(CommandLine.arguments.dropFirst().first ?? "60") ?? 60

func epochMs() -> Int64 { Int64(Date().timeIntervalSince1970 * 1000) }
func emit(_ obj: [String: Any]) {
    var o = obj
    o["epoch_ms"] = epochMs()
    if let d = try? JSONSerialization.data(withJSONObject: o, options: [.sortedKeys]) {
        print(String(decoding: d, as: UTF8.self))
    }
}

var displayCount: UInt32 = 0
CGGetActiveDisplayList(0, nil, &displayCount)
var displays = [CGDirectDisplayID](repeating: 0, count: Int(displayCount))
CGGetActiveDisplayList(displayCount, &displays, &displayCount)
let names = Dictionary(
    uniqueKeysWithValues: NSScreen.screens.compactMap { s -> (CGDirectDisplayID, String)? in
        guard let n = s.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber else { return nil }
        return (CGDirectDisplayID(n.uint32Value), s.localizedName)
    })
for d in displays {
    let b = CGDisplayBounds(d)
    emit([
        "event": "display", "id": d, "name": names[d] ?? "?", "main": CGDisplayIsMain(d) != 0,
        "builtin": CGDisplayIsBuiltin(d) != 0, "asleep": CGDisplayIsAsleep(d) != 0,
        "bounds": [b.origin.x, b.origin.y, b.size.width, b.size.height],
    ])
}
let keyScreen = NSScreen.main.flatMap { $0.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber }
emit(["event": "key_screen", "id": keyScreen?.uint32Value ?? 0])
let mouse = CGEvent(source: nil)?.location ?? .zero
emit(["event": "mouse", "at": [mouse.x, mouse.y], "display": displayAt(mouse)])

func displayAt(_ p: CGPoint) -> UInt32 {
    for d in displays where CGDisplayBounds(d).contains(p) { return d }
    return 0
}

func snapshot() -> [Int: [String: Any]] {
    let list =
        CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
        as? [[String: Any]] ?? []
    var r: [Int: [String: Any]] = [:]
    for w in list {
        guard let num = w[kCGWindowNumber as String] as? Int else { continue }
        let bd = w[kCGWindowBounds as String] as? [String: Double] ?? [:]
        let x = bd["X"] ?? 0, y = bd["Y"] ?? 0, wd = bd["Width"] ?? 0, ht = bd["Height"] ?? 0
        r[num] = [
            "window": num, "owner": w[kCGWindowOwnerName as String] as? String ?? "?",
            "pid": w[kCGWindowOwnerPID as String] as? Int ?? 0, "layer": w[kCGWindowLayer as String] as? Int ?? 0,
            "title": w[kCGWindowName as String] as? String ?? "", "bounds": [x, y, wd, ht],
            "display": displayAt(CGPoint(x: x + wd / 2, y: y + ht / 2)),
        ]
    }
    return r
}

var prev = snapshot()
emit(["event": "baseline", "windows": prev.count])
var front = ""
let end = Date().addingTimeInterval(seconds)
while Date() < end {
    RunLoop.current.run(until: Date().addingTimeInterval(0.025))
    let cur = snapshot()
    for (k, w) in cur where prev[k] == nil { emit(w.merging(["event": "appeared"]) { a, _ in a }) }
    for (k, w) in prev where cur[k] == nil { emit(w.merging(["event": "vanished"]) { a, _ in a }) }
    prev = cur
    let app = NSWorkspace.shared.frontmostApplication
    let f = "\(app?.localizedName ?? "?")/\(app?.processIdentifier ?? 0)"
    if f != front {
        emit(["event": "frontmost", "app": app?.localizedName ?? "?", "pid": app?.processIdentifier ?? 0])
        front = f
    }
}
emit(["event": "end"])
