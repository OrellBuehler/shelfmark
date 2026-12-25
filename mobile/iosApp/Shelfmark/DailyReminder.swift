import Shared
import SwiftUI
import UserNotifications

extension Model {
    func schedule() async {
        let center = UNUserNotificationCenter.current()
        center.removeAllPendingNotificationRequests()
        guard reminder.on else { return }
        let calendar = Calendar.current
        let content = UNMutableNotificationContent()
        content.title = "Time to read"
        content.body = catalog.nudge()
        content.sound = .default
        for ahead in (catalog.hasReadToday() ? 1 : 0) ..< 14 {
            guard
                let day = calendar.date(byAdding: .day, value: ahead, to: calendar.startOfDay(for: .now)),
                let time = calendar.date(bySettingHour: Int(reminder.minute) / 60, minute: Int(reminder.minute) % 60, second: 0, of: day),
                time > .now
            else { continue }
            let parts = calendar.dateComponents([.year, .month, .day, .hour, .minute], from: time)
            let trigger = UNCalendarNotificationTrigger(dateMatching: parts, repeats: false)
            try? await center.add(UNNotificationRequest(identifier: "reminder \(ahead)", content: content, trigger: trigger))
        }
    }
}

struct ReminderSetting: View {
    @EnvironmentObject private var model: Model
    @State private var isRefused = false

    var body: some View {
        let reminder = model.reminder
        Toggle(isOn: Binding(get: { reminder.on }, set: { $0 ? ask() : change(on: false) })) {
            VStack(alignment: .leading, spacing: 2) {
                Text("Remind me to read")
                Small("Once a day, if you have not read or listened yet")
            }
        }
        .alert("Allow notifications for Shelfmark in your phone's settings first.", isPresented: $isRefused) {}
        if reminder.on {
            DatePicker("Time", selection: Binding(get: { time }, set: { change(minute: $0.minuteOfDay) }), displayedComponents: .hourAndMinute)
        }
    }

    private var time: Date {
        let minute = Int(model.reminder.minute)
        let start = Calendar.current.startOfDay(for: .now)
        return Calendar.current.date(bySettingHour: minute / 60, minute: minute % 60, second: 0, of: start) ?? start
    }

    private func ask() {
        Task {
            let granted = try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound])
            if granted == true { change(on: true) } else { isRefused = true }
        }
    }

    private func change(on: Bool? = nil, minute: Int32? = nil) {
        let now = model.reminder
        model.catalog.setReminder(reminder: DailyReminder(on: on ?? now.on, minute: minute ?? now.minute))
    }
}
