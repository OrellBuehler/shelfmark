import Shared
import SwiftUI
import WatchKit

struct PlayerView: View {
    @EnvironmentObject private var model: WatchModel
    @EnvironmentObject private var speaker: PhoneSpeaker
    @Environment(\.dismiss) private var dismiss
    @Environment(\.palette) private var palette
    @State private var chooses = false

    var body: some View {
        let player = model.catalog.player
        Group {
            if let now = speaker.playing {
                VStack(spacing: 6) {
                    ViewThatFits(in: .vertical) {
                        PlaceView(now: now, tellsRest: true)
                        PlaceView(now: now, tellsRest: false)
                    }
                    .frame(maxHeight: .infinity)
                    HStack {
                        Button("Back 15 seconds", systemImage: "gobackward.15") { player.back() }
                        Spacer()
                        Button { player.toggle() } label: {
                            if now.loads {
                                ProgressView()
                            } else {
                                Label(now.plays ? "Pause" : "Play", systemImage: now.plays ? "pause.fill" : "play.fill")
                            }
                        }
                        .buttonStyle(RoundButtonStyle(size: 48, ink: palette.onAccent, paper: palette.accent))
                        Spacer()
                        Button("Forward 30 seconds", systemImage: "goforward.30") { player.forward() }
                    }
                    .buttonStyle(RoundButtonStyle(size: 40, ink: palette.softInk, paper: palette.soft))
                }
                .scenePadding(.horizontal)
                .toolbar {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button("Chapters and speed", systemImage: "list.bullet") { chooses = true }
                    }
                }
                .background { Volume().frame(width: 1, height: 1).opacity(0.01).accessibilityHidden(true) }
                .sheet(isPresented: $chooses) { ChoicesView(player: player, now: now) { chooses = false } }
            } else if speaker.problem != nil {
                Text("This audiobook can't be played. Check the connection to your server, or download it.")
                    .font(.footnote)
                    .multilineTextAlignment(.center)
                    .onDisappear { player.dismiss() }
            }
        }
        .onChange(of: speaker.playing == nil) { _, over in
            if over, player.problem.value == nil { dismiss() }
        }
    }
}

private struct RoundButtonStyle: ButtonStyle {
    let size: CGFloat
    let ink: Int64
    let paper: Int64

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .labelStyle(.iconOnly)
            .font(.system(size: size * 0.44, weight: .semibold))
            .foregroundStyle(Color(argb: ink))
            .tint(Color(argb: ink))
            .frame(width: size, height: size)
            .background(Color(argb: paper), in: .circle)
            .opacity(configuration.isPressed ? 0.6 : 1)
    }
}

private struct PlaceView: View {
    let now: Playing
    let tellsRest: Bool
    @Environment(\.palette) private var palette

    var body: some View {
        let start = now.section?.start ?? 0
        let length = max(1, (now.section?.end ?? now.duration) - start)
        let at = min(max(now.position - start, 0), length)
        VStack(spacing: 2) {
            HStack(spacing: 8) {
                CoverView(entry: now.entry, width: 480).frame(width: 40, height: 40)
                VStack(alignment: .leading, spacing: 1) {
                    Text(now.section?.title ?? now.entry.title).font(.headline).lineLimit(2)
                    Text(now.section == nil ? now.entry.byline : now.entry.title).foregroundStyle(.secondary).lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.bottom, 4)
            ProgressView(value: Double(at), total: Double(length))
                .tint(Color(argb: palette.accent))
                .accessibilityHidden(true)
            Group {
                HStack {
                    Text(AudioKt.clock(time: at))
                    Spacer()
                    Text("-" + AudioKt.clock(time: length - at))
                }
                .monospacedDigit()
                if tellsRest { Text("\(StatsKt.duration(seconds: now.left / 1000)) left") }
            }
            .foregroundStyle(.secondary)
        }
        .font(.caption2)
    }
}

private struct Volume: WKInterfaceObjectRepresentable {
    func makeWKInterfaceObject(context _: Context) -> WKInterfaceVolumeControl {
        let control = WKInterfaceVolumeControl(origin: .local)
        control.focus()
        return control
    }

    func updateWKInterfaceObject(_: WKInterfaceVolumeControl, context _: Context) {}
}

private struct ChoicesView: View {
    let player: Player
    let now: Playing
    let onDone: () -> Void
    @EnvironmentObject private var model: WatchModel
    @Environment(\.palette) private var palette

    var body: some View {
        NavigationStack {
            List {
                Picker("Speed", selection: Binding(get: { now.speed }, set: { player.setSpeed(speed: $0) })) {
                    ForEach(player.speeds.map(\.floatValue), id: \.self) { Text("\($0.formatted())×").tag($0) }
                }
                NavigationLink {
                    SleepView(player: player, now: now)
                } label: {
                    VStack(alignment: .leading) {
                        Text("Sleep timer")
                        Text(now.sleep.map(name) ?? "Off").font(.caption2).foregroundStyle(.secondary)
                    }
                }
                Button("Add bookmark", systemImage: "bookmark") {
                    _ = model.catalog.mark(book: now.book, quote: now.here, ink: nil)
                    WKInterfaceDevice.current().play(.success)
                    onDone()
                }
                if !now.sections.isEmpty {
                    Section("Chapters") {
                        ForEach(now.sections, id: \.index) { chapter in
                            Button {
                                player.seek(position: chapter.start)
                                onDone()
                            } label: {
                                HStack {
                                    Text(chapter.title).fontWeight(chapter.index == now.section?.index ? .bold : nil)
                                    Spacer()
                                    Text(AudioKt.clock(time: chapter.start)).font(.caption2).monospacedDigit().foregroundStyle(.secondary)
                                }
                            }
                        }
                    }
                }
            }
            .tint(Color(argb: palette.accent))
        }
    }

    private func name(_ sleep: Sleep) -> String {
        sleep.minutes.map { "\($0) min" } ?? "End of chapter"
    }
}

private struct SleepView: View {
    let player: Player
    let now: Playing
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        List {
            if now.sleep != nil { choice("Turn off") { player.sleepIn(minutes: nil) } }
            if now.section != nil { choice("End of chapter") { player.sleepAtEnd() } }
            ForEach([10, 15, 30, 45, 60], id: \.self) { minutes in
                choice("\(minutes) min") { player.sleepIn(minutes: KotlinInt(int: Int32(minutes))) }
            }
        }
        .navigationTitle("Sleep timer")
    }

    private func choice(_ name: String, act: @escaping () -> Void) -> some View {
        Button(name) {
            act()
            dismiss()
        }
    }
}
