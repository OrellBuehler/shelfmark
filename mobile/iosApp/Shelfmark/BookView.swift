import Shared
import SwiftUI

struct BookView: View {
    let id: Int64
    let onBrowse: (Pick) -> Void
    @EnvironmentObject private var model: Model
    @Environment(\.colorScheme) private var scheme
    @Environment(\.dismiss) private var dismiss
    @State private var entry: Entry?
    @State private var about = ""
    @State private var opens = false
    @State private var open: OpenBook?
    @State private var failed = false
    @State private var showsMarks = false
    @State private var edits = false

    var body: some View {
        let palette = scheme.palette
        ScrollView {
            if let entry {
                VStack(spacing: 16) {
                    CoverView(entry: entry, width: 800)
                        .frame(width: 200)
                        .shadow(color: .black.opacity(0.25), radius: 12, y: 6)
                    heading(entry)
                    if !entry.isAudiobook { actions(entry) }
                    if entry.playable { listening(entry) }
                    opinion(entry)
                    if !entry.isAudiobook { deliveries(entry) }
                    highlights(entry)
                    tags(entry.tags)
                    Text(about)
                        .textSelection(.enabled)
                        .foregroundStyle(Color(argb: palette.ink))
                        .frame(maxWidth: 640, alignment: .leading)
                }
                .padding(.horizontal, 24)
                .padding(.bottom, 24)
                .frame(maxWidth: .infinity)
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
        .fullScreenCover(item: $open) { open in
            OpenBookView(model: model, open: open)
                .tint(Color(argb: palette.accent))
        }
        .alert("This book can't be opened.", isPresented: $failed) {}
    }

    private func heading(_ entry: Entry) -> some View {
        let size = entry.size.formatted(.byteCount(style: .file))
        let facts: [String?] = [entry.year, entry.publisher, entry.formats.isEmpty ? nil : entry.formats.joined(separator: ", "), size]
        return VStack(spacing: 6) {
            Text(entry.title)
                .font(.title2.bold())
                .foregroundStyle(Color(argb: scheme.palette.ink))
            ForEach(entry.authors, id: \.self) { author in Button(author) { onBrowse(Pick(kind: .authors, name: author)) } }
            if let series = entry.series, let place = entry.place { Button(place) { onBrowse(Pick(kind: .series, name: series)) } }
            Text(facts.compactMap { $0 }.joined(separator: " · "))
                .font(.footnote)
                .foregroundStyle(Color(argb: scheme.palette.muted))
        }
        .multilineTextAlignment(.center)
    }

    @ViewBuilder private func actions(_ entry: Entry) -> some View {
        let spot = model.spots[KotlinLong(value: id)]
        VStack(spacing: 12) {
            if !entry.readable, entry.file == nil {
                Text("The app reads EPUB, PDF and CBZ. This book exists as \(entry.formats.joined(separator: ", ")).")
                    .foregroundStyle(Color(argb: scheme.palette.muted))
                    .multilineTextAlignment(.center)
            } else if let progress = model.progress(of: id) {
                ProgressView(value: progress).padding(.vertical, 20)
                Button("Cancel") { model.catalog.cancelDownload(id: id) }
            } else {
                Button { read(entry) } label: {
                    Group {
                        if let spot {
                            Text("Read on, \(spot.place.totalProgression, format: .percent.precision(.fractionLength(0)))")
                        } else {
                            Text("Read")
                        }
                    }
                    .fontWeight(.semibold)
                    .foregroundStyle(Color(argb: scheme.palette.onAccent))
                    .frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
                .disabled(opens)
                if let device = spot?.device {
                    Text("Last read on \(device)")
                        .font(.footnote)
                        .foregroundStyle(Color(argb: scheme.palette.muted))
                }
                if entry.file == nil {
                    Button("Download") { Task { _ = try? await model.catalog.download(entry: entry) } }
                } else {
                    Button("Remove download") { Task { try? await model.catalog.removeDownload(id: id) } }
                }
            }
        }
        .frame(maxWidth: 480)
    }

    private func listening(_ entry: Entry) -> some View {
        let length = entry.audio?.durationMs ?? 0
        let heard = entry.audiobookId.flatMap { model.heard[$0] }.flatMap { $0.position > 0 && $0.position < length ? $0 : nil }
        let label = heard.map { "Listen on, \(StatsKt.duration(seconds: (length - $0.position) / 1000)) left" } ?? "Listen"
        let narrators = entry.audio?.narrators.joined(separator: ", ") ?? ""
        let facts: [String?] = [narrators.isEmpty ? nil : "Narrated by \(narrators)", StatsKt.duration(seconds: length / 1000)]
        return VStack(spacing: 12) {
            if entry.isAudiobook {
                Button { listen(entry) } label: {
                    Text(label)
                        .fontWeight(.semibold)
                        .foregroundStyle(Color(argb: scheme.palette.onAccent))
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
            } else {
                Button { listen(entry) } label: { Text(label).fontWeight(.semibold).frame(maxWidth: .infinity) }
                    .buttonStyle(.bordered)
                    .controlSize(.large)
            }
            Text(facts.compactMap { $0 }.joined(separator: " · "))
                .font(.footnote)
                .foregroundStyle(Color(argb: scheme.palette.muted))
                .multilineTextAlignment(.center)
            if let progress = model.progress(of: entry.audioKey) {
                ProgressView(value: progress).padding(.vertical, 8)
                Button("Cancel") { model.catalog.cancelDownload(id: entry.audioKey) }
            } else if entry.audioSaved {
                Button("Remove download") { Task { try? await model.catalog.removeAudio(entry: entry) } }
            } else {
                let size = (entry.audio?.size ?? 0).formatted(.byteCount(style: .file))
                Button("Download audiobook, \(size)") { model.catalog.downloadAudio(entry: entry) }
            }
        }
        .frame(maxWidth: 480)
    }

    private func listen(_ entry: Entry) {
        model.catalog.player.open(entry: entry, at: nil)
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
                            .foregroundStyle(Color(argb: chosen ? scheme.palette.onAccent : scheme.palette.ink))
                            .padding(.horizontal, 14)
                            .padding(.vertical, 8)
                            .background(Color(argb: chosen ? scheme.palette.accent : scheme.palette.surface), in: .capsule)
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
            .background(Color(argb: scheme.palette.surface), in: .rect(cornerRadius: 16))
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
                    Button(tag) { onBrowse(Pick(kind: .tags, name: tag)) }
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
            var file = entry.file
            if file == nil { file = try? await model.catalog.download(entry: entry) }
            if let file {
                open = await model.open(Book(id: id, title: entry.title, path: file), dark: scheme == .dark)
                failed = open == nil
            }
            opens = false
        }
    }
}
