// Types into a running app as a person would: keys <pid> "<script>".
// The script is text, with {ret}, {bs}, {end} (⌘↓), {right}, {down},
// {paste} (⌘V) for those keys and {wait} for a pause. Used by the real-machine probe to test editing.
import AppKit
import CoreGraphics

let args = CommandLine.arguments
guard args.count == 3, let pid = pid_t(args[1]) else {
    print("usage: keys <pid> <script>")
    exit(2)
}
if let app = NSRunningApplication(processIdentifier: pid) {
    app.activate(options: [])
}
usleep(600_000)
let source = CGEventSource(stateID: .hidSystemState)

func key(_ code: CGKeyCode, _ flags: CGEventFlags = []) {
    for down in [true, false] {
        let event = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down)
        event?.flags = flags
        event?.post(tap: .cghidEventTap)
        usleep(40_000)
    }
}

func type(_ text: String) {
    for ch in text {
        let units = Array(String(ch).utf16)
        for down in [true, false] {
            let event = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: down)
            event?.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units)
            event?.post(tap: .cghidEventTap)
            usleep(40_000)
        }
    }
}

var rest = Substring(args[2])
while !rest.isEmpty {
    if rest.hasPrefix("{"), let close = rest.firstIndex(of: "}") {
        let name = rest[rest.index(after: rest.startIndex)..<close]
        switch name {
        case "ret": key(36)
        case "bs": key(51)
        case "end": key(125, .maskCommand)
        case "right": key(124)
        case "paste": key(9, .maskCommand)
        case "down": key(125)
        case "wait": usleep(900_000)
        default: type("{\(name)}")
        }
        rest = rest[rest.index(after: close)...]
    } else {
        type(String(rest.first!))
        rest = rest.dropFirst()
    }
}
usleep(500_000)
print("typed")
