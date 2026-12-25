import Shared
import SwiftUI

struct MiniPlayer: View {
    let onOpen: () -> Void
    @EnvironmentObject private var model: Model
    @EnvironmentObject private var speaker: PhoneSpeaker
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let player = model.catalog.player
        if let now = speaker.playing {
            card {
                Button(action: onOpen) {
                    HStack(spacing: 12) {
                        CoverView(entry: now.entry, titled: false).frame(width: 32)
                        VStack(alignment: .leading) {
                            Text(now.entry.title).font(.subheadline.weight(.semibold))
                            Text(now.section?.title ?? now.entry.byline).font(.caption)
                        }
                        .lineLimit(1)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityHint("Show player")
                if now.plays || now.loads {
                    Button("Back 15 seconds", systemImage: "gobackward.15") { player.back() }.frame(minWidth: 40, minHeight: 44)
                } else {
                    Button("Stop listening", systemImage: "xmark") { player.close() }.frame(minWidth: 40, minHeight: 44)
                }
                PlayButton(now: now).frame(width: 40, height: 44)
            }
            .overlay(alignment: .bottomLeading) {
                ProgressView(value: now.fraction).padding(.horizontal, 14)
            }
            .padding(.horizontal, 8)
            .padding(.bottom, 6)
        } else if speaker.problem != nil {
            card {
                Text("This audiobook can't be played. Check the connection to your server.")
                    .font(.subheadline)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Button("Close", systemImage: "xmark") { player.dismiss() }.frame(minWidth: 40, minHeight: 44)
            }
            .padding(.horizontal, 8)
            .padding(.bottom, 6)
        }
    }

    private func card(@ViewBuilder _ content: () -> some View) -> some View {
        HStack(spacing: 8, content: content)
            .labelStyle(.iconOnly)
            .font(.title3)
            .padding(.leading, 12)
            .padding(.trailing, 6)
            .padding(.vertical, 8)
            .foregroundStyle(Color(argb: scheme.palette.softInk))
            .background(Color(argb: scheme.palette.soft), in: .rect(cornerRadius: 14))
            .shadow(color: .black.opacity(0.15), radius: 8, y: 3)
    }
}

private struct PlayButton: View {
    let now: Playing
    @EnvironmentObject private var model: Model

    var body: some View {
        if now.loads {
            ProgressView()
        } else {
            Button(now.plays ? "Pause" : "Play", systemImage: now.plays ? "pause.fill" : "play.fill") { model.catalog.player.toggle() }
        }
    }
}

struct PlayerView: View {
    @EnvironmentObject private var model: Model
    @EnvironmentObject private var speaker: PhoneSpeaker
    @Environment(\.colorScheme) private var scheme
    @Environment(\.dismiss) private var dismiss
    @State private var chooses = false
    @State private var returns = false

    var body: some View {
        let palette = scheme.palette
        NavigationStack {
            Group {
                if let now = speaker.playing {
                    let marks = model.marks[KotlinLong(value: now.book)] ?? []
                    controls(now)
                        .toolbar {
                            ToolbarItem(placement: .topBarLeading) {
                                Button("Close", systemImage: "chevron.down") { dismiss() }
                            }
                            ToolbarItem(placement: .topBarTrailing) {
                                Button("Bookmarks", systemImage: marks.isEmpty ? "bookmark" : "bookmark.fill") { returns = true }
                            }
                            if !now.sections.isEmpty {
                                ToolbarItem(placement: .topBarTrailing) {
                                    Button("Contents", systemImage: "list.bullet") { chooses = true }
                                }
                            }
                        }
                        .sheet(isPresented: $chooses) {
                            ChaptersView(now: now) {
                                model.catalog.player.seek(position: $0.start)
                                chooses = false
                            }
                            .presentationDetents([.medium, .large])
                        }
                        .sheet(isPresented: $returns) {
                            BookmarksView(catalog: model.catalog, now: now, marks: marks) {
                                model.catalog.player.seek(position: $0)
                                returns = false
                            }
                            .presentationDetents([.medium, .large])
                        }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Color(argb: palette.background))
        }
        .tint(Color(argb: palette.accent))
        .onChange(of: speaker.playing == nil) { _, over in
            if over { dismiss() }
        }
    }

    private func controls(_ now: Playing) -> some View {
        let palette = scheme.palette
        let player = model.catalog.player
        return VStack(spacing: 16) {
            CoverView(entry: now.entry, width: 800)
                .shadow(color: .black.opacity(0.25), radius: 12, y: 6)
                .frame(maxHeight: 400)
                .frame(maxHeight: .infinity)
            VStack(spacing: 4) {
                Text(now.entry.title)
                    .font(.title3.bold())
                    .foregroundStyle(Color(argb: palette.ink))
                    .lineLimit(2)
                    .multilineTextAlignment(.center)
                Text(now.section?.title ?? now.entry.byline)
                    .foregroundStyle(Color(argb: palette.muted))
                    .lineLimit(1)
            }
            PlaceBar(player: player, now: now)
            HStack(spacing: 20) {
                if !now.sections.isEmpty {
                    Button("Previous chapter", systemImage: "backward.end.fill") { player.previousSection() }.font(.title2)
                }
                Button("Back 15 seconds", systemImage: "gobackward.15") { player.back() }.font(.largeTitle)
                PlayButton(now: now)
                    .font(.system(size: 34))
                    .tint(Color(argb: palette.onAccent))
                    .frame(width: 76, height: 76)
                    .background(Color(argb: palette.accent), in: .circle)
                Button("Forward 30 seconds", systemImage: "goforward.30") { player.forward() }.font(.largeTitle)
                if !now.sections.isEmpty {
                    Button("Next chapter", systemImage: "forward.end.fill") { player.nextSection() }.font(.title2)
                }
            }
            .labelStyle(.iconOnly)
            HStack {
                SpeedMenu(player: player, speed: now.speed).frame(maxWidth: .infinity)
                SleepMenu(player: player, now: now).frame(maxWidth: .infinity)
            }
            .padding(.vertical, 8)
        }
        .frame(maxWidth: 480)
        .padding(.horizontal, 24)
    }
}

private struct PlaceBar: View {
    let player: Player
    let now: Playing
    @Environment(\.colorScheme) private var scheme
    @State private var dragged: Double?

    var body: some View {
        let start = now.section?.start ?? 0
        let length = max(1, (now.section?.end ?? now.duration) - start)
        let place = dragged ?? min(max(Double(now.position - start) / Double(length), 0), 1)
        let at = Int64(place * Double(length))
        VStack(spacing: 4) {
            Slider(value: Binding(get: { place }, set: { dragged = $0 })) {
                Text(now.section == nil ? "Place in the book" : "Place in the chapter")
            } onEditingChanged: { drags in
                guard !drags, let end = dragged else { return }
                player.seek(position: start + Int64(end * Double(length)))
                dragged = nil
            }
            ZStack {
                HStack {
                    Text(AudioKt.clock(time: at))
                    Spacer()
                    Text("-" + AudioKt.clock(time: length - at))
                }
                Text("\(StatsKt.duration(seconds: now.left / 1000)) left · \(now.fraction, format: .percent.precision(.fractionLength(0)))")
            }
            .font(.caption.monospacedDigit())
            .foregroundStyle(Color(argb: scheme.palette.muted))
        }
    }
}

private struct SpeedMenu: View {
    let player: Player
    let speed: Float

    var body: some View {
        Menu {
            Picker("Speed", selection: Binding(get: { speed }, set: { player.setSpeed(speed: $0) })) {
                ForEach(player.speeds.map(\.floatValue), id: \.self) { Text(name($0)).tag($0) }
            }
        } label: {
            Text(name(speed)).font(.headline).frame(minWidth: 60, minHeight: 44)
        }
        .accessibilityLabel("Speed \(name(speed))")
    }

    private func name(_ speed: Float) -> String {
        "\(speed.formatted())×"
    }
}

private struct SleepMenu: View {
    let player: Player
    let now: Playing

    var body: some View {
        Menu {
            if now.sleep != nil { Button("Turn off") { player.sleepIn(minutes: nil) } }
            if now.section != nil { Button("End of chapter") { player.sleepAtEnd() } }
            ForEach([10, 15, 30, 45, 60], id: \.self) { minutes in
                Button("\(minutes) min") { player.sleepIn(minutes: KotlinInt(int: Int32(minutes))) }
            }
        } label: {
            HStack {
                Image(systemName: "moon")
                if let sleep = now.sleep { Text(sleep.minutes.map { "\($0) min" } ?? "End of chapter") }
            }
            .font(.headline)
            .frame(minWidth: 60, minHeight: 44)
        }
        .accessibilityLabel("Sleep timer")
    }
}

private struct BookmarksView: View {
    let catalog: Catalog
    let now: Playing
    let marks: [Marking]
    let onChoose: (Int64) -> Void

    var body: some View {
        List {
            Button { _ = catalog.mark(book: now.book, quote: now.here, ink: nil) } label: {
                HStack {
                    Label("Add bookmark", systemImage: "plus")
                    Spacer()
                    Text(AudioKt.clock(time: now.position)).monospacedDigit().foregroundStyle(.secondary)
                }
                .contentShape(.rect)
            }
            ForEach(marks, id: \.id) { mark in
                let at = mark.position?.int64Value ?? 0
                HStack {
                    Button { onChoose(at) } label: {
                        HStack {
                            Text(mark.title).lineLimit(2)
                            Spacer()
                            Text(AudioKt.clock(time: at)).monospacedDigit().foregroundStyle(.secondary)
                        }
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    Button("Remove bookmark at \(AudioKt.clock(time: at))", systemImage: "xmark") { catalog.remove(mark: mark) }
                        .labelStyle(.iconOnly)
                        .buttonStyle(.borderless)
                        .foregroundStyle(.secondary)
                }
            }
        }
    }
}

private struct ChaptersView: View {
    let now: Playing
    let onChoose: (AudioChapter) -> Void

    var body: some View {
        let current = now.section?.index
        ScrollViewReader { list in
            List(now.sections, id: \.index) { chapter in
                Button { onChoose(chapter) } label: {
                    HStack {
                        Text(chapter.title).fontWeight(chapter.index == current ? .bold : nil)
                        Spacer()
                        Text(AudioKt.clock(time: chapter.start)).monospacedDigit().foregroundStyle(.secondary)
                    }
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
            }
            .onAppear { if let current { list.scrollTo(current, anchor: .center) } }
        }
    }
}
