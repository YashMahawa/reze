import SwiftUI
import UserNotifications

/// When the signature Reze was installed with runs out, and reminders before it does.
/// SideStore's refresh gives iOS a new date but leaves the one in the app as it was,
/// so the reader says when they refreshed.
@MainActor @Observable
final class Expiry: NSObject, UNUserNotificationCenterDelegate {
    static let shared = Expiry()
    private let store = UserDefaults.standard
    /// The date in the app's own profile; none in a copy from the App Store or a simulator.
    private let signed: Date? = {
        #if DEBUG
        if let hours = UserDefaults.standard.string(forKey: "expires").flatMap(Double.init) { return .now + hours * 3600 }
        #endif
        guard let url = Bundle.main.url(forResource: "embedded", withExtension: "mobileprovision"), let data = try? Data(contentsOf: url),
              let from = data.range(of: Data("<?xml".utf8)), let to = data.range(of: Data("</plist>".utf8), in: from.lowerBound..<data.endIndex),
              let plist = try? PropertyListSerialization.propertyList(from: data[from.lowerBound..<to.upperBound], format: nil) as? [String: Any] else { return nil }
        return plist["ExpirationDate"] as? Date
    }()
    private(set) var refreshed: Date?
    private(set) var reminds: Bool
    private(set) var refused = false

    override init() {
        refreshed = store.object(forKey: "refreshed") as? Date
        reminds = store.bool(forKey: "remindRefresh")
        super.init()
        let center = UNUserNotificationCenter.current()
        center.delegate = self
        center.setNotificationCategories([UNNotificationCategory(identifier: "refresh", actions: [
            UNNotificationAction(identifier: "open", title: String(localized: "Open SideStore"), options: .foreground),
            UNNotificationAction(identifier: "done", title: String(localized: "I refreshed it")),
        ], intentIdentifiers: [])])
    }

    static let week: TimeInterval = 7 * 86400
    /// When Reze stops opening: the later of its own date and a week after the last refresh.
    var date: Date? {
        guard let signed else { return nil }
        return max(signed, refreshed.map { $0 + Self.week } ?? signed)
    }
    /// Past its date and still open: it was refreshed, and Reze was not told when.
    var unsure: Bool { date.map { $0 < .now } ?? false }

    func remind(_ on: Bool) {
        guard on else { reminds = false; store.set(false, forKey: "remindRefresh"); return plan() }
        Task {
            let allowed = (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound])) ?? false
            refused = !allowed
            reminds = allowed
            store.set(allowed, forKey: "remindRefresh")
            plan()
        }
    }
    func done() {
        refreshed = .now
        store.set(refreshed, forKey: "refreshed")
        plan()
    }
    /// A day and 8 hours before `date`, those still to come.
    nonisolated static func reminders(before date: Date, now: Date = .now) -> [(hours: Int, at: Date)] {
        [24, 8].map { ($0, date - Double($0) * 3600) }.filter { $0.at > now }
    }
    /// Sets the two reminders again for the date as it is now.
    func plan() {
        let center = UNUserNotificationCenter.current()
        center.removePendingNotificationRequests(withIdentifiers: ["refresh-24", "refresh-8"])
        guard reminds, let date else { return }
        for (hours, at) in Self.reminders(before: date) {
            let note = UNMutableNotificationContent()
            note.title = String(localized: "Refresh Reze in SideStore")
            note.body = String(localized: "Reze stops opening in \(hours) hours. Your notes stay either way.")
            note.sound = .default
            note.categoryIdentifier = "refresh"
            center.add(UNNotificationRequest(identifier: "refresh-\(hours)", content: note, trigger: UNTimeIntervalNotificationTrigger(timeInterval: at.timeIntervalSinceNow, repeats: false)))
        }
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification) async -> UNNotificationPresentationOptions { [.banner, .sound] }
    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse) async {
        let id = response.actionIdentifier
        await MainActor.run {
            if id == "done" { done() } else if let url = URL(string: "sidestore://"), UIApplication.shared.canOpenURL(url) { UIApplication.shared.open(url) }
        }
    }
}

struct ExpirySection: View {
    @State private var expiry = Expiry.shared
    var body: some View {
        if let date = expiry.date {
            Section {
                LabeledContent { if expiry.unsure { Text("Not known") } else { Text(date, format: .dateTime.weekday().day().month().hour().minute()) } } label: { Glyph("Works until", "calendar.badge.clock") }
                Toggle(isOn: Binding { expiry.reminds } set: { expiry.remind($0) }) { Glyph("Remind me to refresh", "bell.badge") }
                Button { withAnimation { expiry.done() } } label: { Glyph("I refreshed it just now", "checkmark.circle") }.buttonStyle(.plain)
            } header: { Text("Weekly refresh") } footer: {
                if expiry.refused { Text("Notifications are off for Reze. Turn them on in iOS Settings.") }
                else { Text("Reminds you 24 hours and 8 hours before Reze needs a refresh. iOS doesn’t tell Reze when SideStore refreshed it, so tap “I refreshed it” here or on the reminder.") }
            }
        }
    }
}
