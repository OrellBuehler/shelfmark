import Shared
import SwiftUI

struct BookView: View {
    let id: Int64
    @EnvironmentObject private var model: Model
    @Environment(\.colorScheme) private var scheme
    @Environment(\.palette) private var palette
    @Environment(\.dismiss) private var dismiss
    @State private var entry: Entry?
    @State private var about = ""
    @State private var opens = false
    @State private var open: OpenBook?
    @State private var showsMarks = false
    @State private var edits = false
    @State private var showsAll = false

    var body: some View {
        ScrollView {
            if let entry {
                VStack(spacing: 24) {
                    VStack(spacing: 20) {
                        CoverView(entry: entry, width: 800)
                            .frame(width: 168)
                            .shadow(color: .black.opacity(0.3), radius: 16, y: 8)
                        heading(entry)
                        actions(entry)
                        opinion(entry)
                        if !about.isEmpty { aboutText }
                        highlights(entry)
                        downloads(entry)
                        onWatch(entry)
                        if !entry.isAudiobook { deliveries(entry) }
                        details(entry)
                        tags(entry.tags)
                    }
                    .padding(.horizontal, 24)
                    if let series = entry.series {
                        MoreBooks(title: "More in \(series)", pick: Pick(kind: .series, name: series)) { $0.id != id }
                    }
                    if let author = entry.authors.first {
                        MoreBooks(title: "More by \(author)", pick: Pick(kind: .authors, name: author)) {
                            $0.id != id && (entry.series == nil || $0.series != entry.series)
                        }
                    }
                }
                .padding(.bottom, 24)
                .frame(maxWidth: .infinity)
                .background(alignment: .top) { Backdrop(entry: entry) }
            }
        }
        .background(Color(argb: palette.background))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if model.account?.isAdmin == true, entry?.isAudiobook == false { Button("Edit", systemImage: "pencil") { edits = true } }
        }
        .sheet(isPresented: $edits) {
            if let entry { EditView(entry: entry) { dismiss() } }
        }
        .task { for await found in model.catalog.entry(id: id) { entry = found } }
        .task { for await text in model.catalog.about(id: id) { about = text } }
        .task { try? await model.catalog.sync() }
        .fullScreenCover(item: $open) { OpenBookView(model: model, open: $0) }
    }

    private func heading(_ entry: Entry) -> some View {
        let narrators = entry.playable ? entry.audio?.narrators.joined(separator: ", ") ?? "" : ""
        return VStack(spacing: 6) {
            Text(entry.title)
                .font(.title2.bold())
                .foregroundStyle(Color(argb: palette.ink))
            ForEach(entry.authors, id: \.self) { author in
                NavigationLink(author, value: Route.shelf(Pick(kind: .authors, name: author)))
            }
            if let series = entry.series, let place = entry.place {
                NavigationLink(place, value: Route.shelf(Pick(kind: .series, name: series)))
            }
            if !narrators.isEmpty { Muted(text: "Narrated by \(narrators)") }
        }
        .multilineTextAlignment(.center)
    }

    private func actions(_ entry: Entry) -> some View {
        let spot = model.spots[KotlinLong(value: id)]
        let hasBook = !entry.isAudiobook && (entry.readable || entry.file != nil)
        let facts = [spot?.device.map { "Last read on \($0)" }, model.catalog.timeLeft(id: id)].compactMap { $0 }
        return VStack(spacing: 10) {
            if !hasBook, !entry.isAudiobook {
                Text("The app reads EPUB, PDF and CBZ. This book exists as \(entry.formats.joined(separator: ", ")).")
                    .foregroundStyle(Color(argb: palette.muted))
                    .multilineTextAlignment(.center)
            }
            if hasBook {
                let label = spot.map { "Read on, \($0.place.totalProgression.formatted(.percent.precision(.fractionLength(0))))" } ?? "Read"
                strong(label, "book") { read(entry) }.disabled(opens || model.progress(of: id) != nil)
            }
            if entry.playable {
                if hasBook {
                    Button { listen(entry) } label: { wide(listening(entry), "headphones") }
                        .buttonStyle(.bordered)
                        .controlSize(.large)
                } else {
                    strong(listening(entry), "headphones") { listen(entry) }
                }
            }
            if !facts.isEmpty { Muted(text: facts.joined(separator: " · ")) }
        }
        .frame(maxWidth: 480)
    }

    private func strong(_ label: String, _ image: String, action: @escaping () -> Void) -> some View {
        Button(action: action) { wide(label, image).foregroundStyle(Color(argb: palette.onAccent)) }
            .buttonStyle(.borderedProminent)
            .controlSize(.large)
    }

    private func wide(_ label: String, _ image: String) -> some View {
        HStack(spacing: 10) {
            Image(systemName: image).accessibilityHidden(true)
            Text(label)
        }
        .fontWeight(.semibold)
        .frame(maxWidth: .infinity)
    }

    private func listening(_ entry: Entry) -> String {
        let length = entry.audio?.durationMs ?? 0
        guard let at = entry.audiobookId.flatMap({ model.heard[$0] })?.position, at > 0, at < length else { return "Listen" }
        return "Listen on, \(StatsKt.duration(seconds: (length - at) / 1000)) left"
    }

    private func listen(_ entry: Entry) {
        model.catalog.player.open(entry: entry, at: nil)
    }

    private var aboutText: some View {
        VStack(alignment: .leading, spacing: 8) {
            Heading(title: "About this book")
            Text(about)
                .lineLimit(showsAll ? nil : 5)
                .textSelection(.enabled)
                .foregroundStyle(Color(argb: palette.ink))
            if about.count > 240 { Button(showsAll ? "Show less" : "Show more") { showsAll.toggle() } }
        }
        .frame(maxWidth: 640, alignment: .leading)
    }

    @ViewBuilder private func downloads(_ entry: Entry) -> some View {
        let hasBook = !entry.isAudiobook && (entry.readable || entry.file != nil)
        if hasBook || entry.playable {
            Panel {
                Heading(title: "On this phone")
                if hasBook {
                    let size = entry.size.formatted(.byteCount(style: .file))
                    DownloadLine(
                        name: "Ebook",
                        facts: [entry.format, size].compactMap { $0 }.joined(separator: " · "),
                        progress: model.progress(of: id),
                        isSaved: entry.file != nil,
                        label: "Download",
                        onGet: { Task { _ = try? await model.catalog.download(entry: entry) } },
                        onCancel: { model.catalog.cancelDownload(id: id) },
                        onRemove: { Task { try? await model.catalog.removeDownload(id: id) } }
                    )
                }
                if entry.playable {
                    let size = (entry.audio?.size ?? 0).formatted(.byteCount(style: .file))
                    DownloadLine(
                        name: "Audiobook",
                        facts: "\(StatsKt.duration(seconds: (entry.audio?.durationMs ?? 0) / 1000)) · \(size)",
                        progress: model.progress(of: entry.audioKey),
                        isSaved: entry.audioSaved,
                        label: "Download audiobook, \(size)",
                        onGet: { model.catalog.downloadAudio(entry: entry) },
                        onCancel: { model.catalog.cancelDownload(id: entry.audioKey) },
                        onRemove: { Task { try? await model.catalog.removeAudio(entry: entry) } }
                    )
                }
            }
        }
    }

    @ViewBuilder private func onWatch(_ entry: Entry) -> some View {
        if model.watch != .none, entry.playable {
            Panel {
                HStack(spacing: 12) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Apple Watch").font(.headline).accessibilityAddTraits(.isHeader)
                        WatchFacts(entry: entry)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    WatchButtons(entry: entry)
                }
                NavigationLink("All audiobooks on your watch", value: Route.watch)
                    .font(.subheadline)
                    .padding(.top, 12)
            }
        }
    }

    @ViewBuilder private func details(_ entry: Entry) -> some View {
        let facts: [(String, String?)] = [
            ("Your time", model.stats?.spent(entry: entry)),
            ("Published", entry.year),
            ("Publisher", entry.publisher),
            ("Files", entry.formats.isEmpty ? nil : entry.formats.joined(separator: ", ")),
        ]
        let known = facts.filter { $0.1 != nil }
        if !known.isEmpty {
            Panel {
                Heading(title: "Details")
                ForEach(known, id: \.0) { fact in
                    HStack(alignment: .firstTextBaseline, spacing: 16) {
                        Text(fact.0).foregroundStyle(Color(argb: palette.muted))
                        Spacer()
                        Text(fact.1 ?? "").multilineTextAlignment(.trailing)
                    }
                    .font(.subheadline)
                    .padding(.top, 10)
                    .accessibilityElement(children: .combine)
                }
            }
        }
    }

    private func opinion(_ entry: Entry) -> some View {
        let rating = entry.myRating?.intValue ?? 0
        return VStack(spacing: 12) {
            HStack {
                ForEach(Status.allCases, id: \.self) { status in
                    let chosen = status == entry.state
                    Button { model.catalog.setStatus(entry: entry, status: chosen ? nil : status) } label: {
                        Text(status.label)
                            .font(.subheadline)
                            .foregroundStyle(Color(argb: chosen ? palette.onAccent : palette.ink))
                            .padding(.horizontal, 14)
                            .padding(.vertical, 8)
                            .background(Color(argb: chosen ? palette.accent : palette.surface), in: .capsule)
                    }
                    .accessibilityAddTraits(chosen ? .isSelected : [])
                }
            }
            HStack(spacing: 4) {
                ForEach(1 ..< 6, id: \.self) { star in
                    let full = star * 2
                    Button {
                        model.catalog.rate(entry: entry, rating: rating == full - 1 ? nil : KotlinInt(int: Int32(rating == full ? full - 1 : full)))
                    } label: {
                        Image(systemName: rating >= full ? "star.fill" : rating == full - 1 ? "star.leadinghalf.filled" : "star")
                            .font(.title3)
                            .frame(width: 44, height: 44)
                    }
                    .accessibilityLabel(star == 1 ? "1 star" : "\(star) stars")
                }
            }
        }
    }

    @ViewBuilder private func deliveries(_ entry: Entry) -> some View {
        if let readers = model.readers, !readers.isEmpty {
            let parcels = model.catalog.devices.parcels(book: entry, readers: readers, sent: model.parcels)
            VStack(spacing: 12) {
                ForEach(Array(zip(readers, parcels)), id: \.0.target) { reader, parcel in
                    DeliveryRow(name: reader.name, parcel: parcel)
                }
            }
            .padding(16)
            .frame(maxWidth: 480)
            .background(Color(argb: palette.surface), in: .rect(cornerRadius: 16))
        }
    }

    @ViewBuilder private func highlights(_ entry: Entry) -> some View {
        if id > 0, let marks = model.marks[KotlinLong(value: id)] {
            let reading = model.catalog.reading(id: id)
            Button(marks.count == 1 ? "1 highlight or bookmark" : "\(marks.count) highlights and bookmarks") { showsMarks = true }
                .sheet(isPresented: $showsMarks) {
                    NavigationStack {
                        MarksView(model: model, entry: entry, marks: marks, page: { reading.page(at: $0)?.intValue }, onOpen: nil)
                            .navigationTitle("Highlights")
                            .navigationBarTitleDisplayMode(.inline)
                            .toolbar {
                                ToolbarItem(placement: .confirmationAction) { Button("Done") { showsMarks = false } }
                            }
                    }
                }
        }
    }

    private func tags(_ tags: [String]) -> some View {
        ScrollView(.horizontal) {
            HStack {
                ForEach(tags, id: \.self) { tag in
                    NavigationLink(tag, value: Route.shelf(Pick(kind: .tags, name: tag)))
                        .font(.footnote)
                        .buttonStyle(.bordered)
                        .buttonBorderShape(.capsule)
                }
            }
        }
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
        .fixedSize(horizontal: false, vertical: true)
    }

    private func read(_ entry: Entry) {
        opens = true
        Task {
            open = await model.open(entry, dark: scheme == .dark)
            opens = false
        }
    }
}

private struct Backdrop: View {
    let entry: Entry
    @EnvironmentObject private var model: Model
    @State private var image: UIImage?

    var body: some View {
        Color.clear
            .frame(height: 440)
            .overlay {
                if let image { Image(uiImage: image).resizable().scaledToFill().blur(radius: 48).opacity(0.5) }
            }
            .clipped()
            .mask(LinearGradient(colors: [.black, .clear], startPoint: .top, endPoint: .bottom))
            .offset(y: -120)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
            .task(id: entry.lastModified) { image = entry.pictured ? await model.cover(entry, width: 400) : nil }
    }
}

private struct DownloadLine: View {
    let name: String
    let facts: String
    let progress: Double?
    let isSaved: Bool
    let label: String
    let onGet: () -> Void
    let onCancel: () -> Void
    let onRemove: () -> Void

    var body: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(name)
                if let progress { ProgressView(value: progress) } else { Muted(text: facts) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if progress != nil {
                Button("Cancel", action: onCancel)
            } else if isSaved {
                Button("Remove download", action: onRemove)
            } else {
                Button(action: onGet) { Image(systemName: "arrow.down.circle").font(.title2) }
                    .accessibilityLabel(label)
            }
        }
        .buttonStyle(.borderless)
        .padding(.top, 12)
    }
}

private struct MoreBooks: View {
    let title: String
    let pick: Pick
    let fits: (Entry) -> Bool
    @EnvironmentObject private var model: Model
    @State private var entries: [Entry] = []

    var body: some View {
        let shown = entries.filter(fits).prefix(12)
        VStack {
            if !shown.isEmpty {
                Strip(title: title, onAll: nil) {
                    ForEach(shown, id: \.id) { BookLink(entry: $0, numbered: pick.kind == .series).frame(width: 112) }
                }
            }
        }
        .task(id: pick) { for await found in model.catalog.books(pick: pick) { entries = found ?? [] } }
    }
}
