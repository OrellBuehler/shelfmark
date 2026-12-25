import PhotosUI
import Shared
import SwiftUI

private struct Fields {
    var title: String
    var authors: [String]
    var series: String
    var number: String
    var tags: [String]
    var publisher: String
    var published: String
    var languages: [String]
    var identifiers: [String: String]
    var isbn: String
    var about: String
    var cover: String?
    var hasCover: Bool

    init(_ draft: Draft) {
        title = draft.title
        authors = draft.authors
        series = draft.series
        number = draft.number
        tags = draft.tags
        publisher = draft.publisher
        published = draft.published
        languages = draft.languages
        identifiers = draft.identifiers
        isbn = draft.isbn
        about = draft.about
        cover = draft.cover
        hasCover = draft.hasCover
    }

    var draft: Draft {
        let draft = Draft(
            title: title,
            authors: authors,
            series: series,
            number: number,
            tags: tags,
            publisher: publisher,
            published: published,
            languages: languages,
            identifiers: identifiers,
            about: about,
            cover: cover,
            hasCover: hasCover
        )
        return isbn == draft.isbn ? draft : draft.withIsbn(isbn: isbn)
    }
}

struct EditView: View {
    let entry: Entry
    let onDeleted: () -> Void
    @EnvironmentObject private var model: Model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.colorScheme) private var scheme
    @State private var editing: Editing?
    @State private var fields: Fields?
    @State private var typed: [Topic: String] = [:]
    @State private var problem: String?
    @State private var works = false
    @State private var finds = false
    @State private var leaves = false
    @State private var deletes = false
    @State private var adds = false
    @State private var removes: String?
    @State private var photo: PhotosPickerItem?
    @FocusState private var focus: Topic?

    var body: some View {
        let palette = scheme.palette
        NavigationStack {
            Form {
                if let editing, let form = Binding($fields) {
                    Group {
                        picture(form)
                        texts(form, editing)
                        names(.authors, "Add an author", editing)
                        names(.tags, "Add a tag", editing)
                        names(.languages, "Add a language", editing)
                        Section("Description") {
                            TextField("Description", text: form.about, prompt: Text(""), axis: .vertical).lineLimit(4...)
                        }
                        files
                        Button("Delete book", role: .destructive) { deletes = true }
                            .frame(maxWidth: .infinity)
                    }
                    .listRowBackground(Color(argb: palette.surface))
                }
            }
            .scrollContentBackground(.hidden)
            .background(Color(argb: palette.background))
            .overlay { if fields == nil, problem == nil { Loading() } }
            .navigationTitle("Edit book")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { if changed { leaves = true } else { dismiss() } }
                }
                ToolbarItem(placement: .confirmationAction) {
                    if works {
                        ProgressView()
                    } else {
                        Button("Save", action: save).disabled(fields == nil)
                    }
                }
            }
            .navigationDestination(isPresented: $finds) {
                if let editing, let draft {
                    FindView(editing: editing, draft: draft) { found in
                        fields = Fields(found)
                        typed = [:]
                        finds = false
                    }
                }
            }
            .confirmationDialog("Leave without saving your changes?", isPresented: $leaves, titleVisibility: .visible) {
                Button("Discard", role: .destructive) { dismiss() }
            }
            .alert("Delete this book?", isPresented: $deletes) {
                Button("Delete", role: .destructive, action: delete)
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("The book and its files are deleted from the server, for everyone. This cannot be undone.")
            }
        }
        .tint(Color(argb: palette.accent))
        .interactiveDismissDisabled(changed || works)
        .alert("That did not work.", isPresented: Binding(get: { problem != nil }, set: { if !$0 { problem = nil } })) {} message: {
            Text(problem ?? "")
        }
        .task {
            guard editing == nil else { return }
            let editing = model.catalog.editing(entry: entry)
            problem = try? await editing.open()
            fields = editing.saved.map { Fields($0) }
            self.editing = editing
        }
    }

    private var draft: Draft? {
        fields.map { typed.reduce($0.draft) { $0.add(topic: $1.key, name: $1.value) } }
    }

    private var changed: Bool {
        guard let draft, let saved = editing?.saved else { return false }
        return !draft.isEqual(saved)
    }

    private func picture(_ form: Binding<Fields>) -> some View {
        let cover = form.wrappedValue.cover
        return Section {
            VStack(spacing: 14) {
                Group {
                    if let cover {
                        Sleeve(title: form.wrappedValue.title, byline: "", paint: entry.paint, image: cover.isEmpty ? nil : cover) {
                            cover.contains("://") ? await model.picture(cover) : UIImage(contentsOfFile: cover)
                        }
                    } else {
                        CoverView(entry: entry)
                    }
                }
                .frame(width: 140)
                HStack(spacing: 24) {
                    PhotosPicker("Choose picture", selection: $photo, matching: .images)
                    if cover.map({ !$0.isEmpty }) ?? form.wrappedValue.hasCover { Button("Remove") { form.wrappedValue.cover = "" } }
                }
                Button("Find details online") { finds = true }
                    .buttonStyle(.bordered)
                    .buttonBorderShape(.capsule)
            }
            .buttonStyle(.borderless)
            .frame(maxWidth: .infinity)
        }
        .listRowBackground(Color.clear)
        .onChange(of: photo) { _, photo in
            guard let photo else { return }
            Task {
                guard let data = try? await photo.loadTransferable(type: Data.self), let path = savedPicture(data) else { return }
                fields?.cover = path
            }
        }
    }

    private func texts(_ form: Binding<Fields>, _ editing: Editing) -> some View {
        Section {
            field("Title", form.title)
            LabeledContent("Series") { input("Series", form.series).focused($focus, equals: .series) }
            if focus == .series {
                ForEach(editing.suggest(topic: .series, typed: form.wrappedValue.series, draft: form.wrappedValue.draft), id: \.self) { name in
                    Button(name) { form.wrappedValue.series = name }
                }
            }
            field("Number", form.number).keyboardType(.decimalPad)
            field("Publisher", form.publisher)
            field("Published", form.published)
            field("ISBN", form.isbn).autocorrectionDisabled()
        }
    }

    private func field(_ label: String, _ text: Binding<String>) -> some View {
        LabeledContent(label) { input(label, text) }
    }

    private func input(_ label: String, _ text: Binding<String>) -> some View {
        TextField(label, text: text, prompt: Text(""), axis: .vertical).multilineTextAlignment(.trailing)
    }

    @ViewBuilder private func names(_ topic: Topic, _ hint: String, _ editing: Editing) -> some View {
        let text = typed[topic] ?? ""
        if let draft = fields?.draft {
            Section(topic.label) {
                ForEach(draft.names(topic: topic), id: \.self) { name in
                    HStack {
                        Text(name).frame(maxWidth: .infinity, alignment: .leading)
                        Button("Remove \(name)", systemImage: "xmark") { fields = Fields(draft.remove(topic: topic, name: name)) }
                            .labelStyle(.iconOnly)
                            .buttonStyle(.borderless)
                            .foregroundStyle(Color(argb: scheme.palette.muted))
                    }
                }
                TextField(hint, text: Binding(get: { text }, set: { typed[topic] = $0 }))
                    .autocorrectionDisabled()
                    .submitLabel(.done)
                    .onSubmit { add(topic, text) }
                ForEach(editing.suggest(topic: topic, typed: text, draft: draft), id: \.self) { name in
                    Button(name) { add(topic, name) }
                }
            }
        }
    }

    private func add(_ topic: Topic, _ name: String) {
        fields = fields.map { Fields($0.draft.add(topic: topic, name: name)) }
        typed[topic] = nil
    }

    private var files: some View {
        let formats = (model.books?.first { $0.id == entry.id } ?? entry).formats
        return Section("Files") {
            ForEach(formats, id: \.self) { format in
                HStack {
                    Text(format).frame(maxWidth: .infinity, alignment: .leading)
                    if formats.count > 1 { Button("Remove") { removes = format }.buttonStyle(.borderless) }
                }
            }
            Button("Add a file") { adds = true }
        }
        .disabled(works)
        .fileImporter(isPresented: $adds, allowedContentTypes: [.item]) { result in
            guard case let .success(file) = result else { return }
            work { try await editing?.add(file: await upload(file)) } done: {}
        }
        .alert("Delete this file from the server?", isPresented: Binding(get: { removes != nil }, set: { if !$0 { removes = nil } })) {
            Button("Remove", role: .destructive) { [removes] in
                if let removes { work { try await editing?.remove(format: removes) } done: {} }
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("This cannot be undone.")
        }
    }

    private func save() {
        guard let draft else { return }
        work { try await editing?.save(draft: draft) } done: { dismiss() }
    }

    private func delete() {
        work { try await model.catalog.delete(entry: entry) } done: {
            dismiss()
            onDeleted()
        }
    }

    private func work(_ action: @escaping @MainActor () async throws -> String?, done: @escaping @MainActor () -> Void) {
        works = true
        Task {
            problem = try? await action()
            works = false
            if problem == nil { done() }
        }
    }
}

private struct FindView: View {
    let editing: Editing
    let draft: Draft
    let onTake: (Draft) -> Void
    @EnvironmentObject private var model: Model
    @Environment(\.colorScheme) private var scheme
    @State private var title = ""
    @State private var authors = ""
    @State private var isbn = ""
    @State private var search = 0
    @State private var matches: [Match]?
    @State private var problem: String?
    @State private var match: Match?

    var body: some View {
        let palette = scheme.palette
        Form {
            Group {
                Section {
                    TextField("Title", text: $title)
                    TextField("Authors", text: $authors)
                    TextField("ISBN", text: $isbn)
                    Button("Search") { search += 1 }.disabled(title.isEmpty && isbn.isEmpty)
                }
                .autocorrectionDisabled()
                Section {
                    ForEach(Array((matches ?? []).enumerated()), id: \.offset) { _, match in
                        Button { self.match = match } label: { row(match) }
                    }
                    if let problem {
                        Text(problem).foregroundStyle(.red)
                    } else if matches == nil {
                        ProgressView().frame(maxWidth: .infinity)
                    } else if matches?.isEmpty == true {
                        Text("Nothing found. Try fewer words, or the author's name on its own.").foregroundStyle(Color(argb: palette.muted))
                    }
                }
            }
            .listRowBackground(Color(argb: palette.surface))
        }
        .scrollContentBackground(.hidden)
        .background(Color(argb: palette.background))
        .navigationTitle("Find details online")
        .navigationBarTitleDisplayMode(.inline)
        .navigationDestination(isPresented: Binding(get: { match != nil }, set: { if !$0 { match = nil } })) {
            if let match { OffersView(match: match, offers: draft.compare(match: match), onTake: { onTake(draft.take(match: match, chosen: $0)) }) }
        }
        .task(id: search) {
            if search == 0 {
                guard matches == nil else { return }
                title = draft.title
                authors = draft.authors.joined(separator: ", ")
                isbn = draft.isbn
            }
            matches = nil
            problem = try? await editing.find(title: title, authors: authors, isbn: isbn)
            if !Task.isCancelled { matches = editing.matches.value }
        }
    }

    private func row(_ match: Match) -> some View {
        HStack(spacing: 12) {
            MatchCover(match: match).frame(width: 52)
            VStack(alignment: .leading, spacing: 2) {
                Text(match.title).font(.subheadline.weight(.semibold)).foregroundStyle(Color(argb: scheme.palette.ink)).lineLimit(2)
                Text(match.byline).font(.footnote).foregroundStyle(Color(argb: scheme.palette.ink))
                Text(match.detail).font(.footnote).foregroundStyle(Color(argb: scheme.palette.muted))
            }
            .lineLimit(1)
        }
    }
}

private struct OffersView: View {
    let match: Match
    let offers: [Difference]
    let onTake: ([Difference]) -> Void
    @Environment(\.colorScheme) private var scheme
    @State private var taken: Set<Topic>

    init(match: Match, offers: [Difference], onTake: @escaping ([Difference]) -> Void) {
        self.match = match
        self.offers = offers
        self.onTake = onTake
        _taken = State(initialValue: Set(offers.filter(\.suggested).map(\.topic)))
    }

    var body: some View {
        let palette = scheme.palette
        List {
            ForEach(offers, id: \.topic) { offer in
                Toggle(isOn: Binding(get: { taken.contains(offer.topic) }, set: { on in
                    if on { taken.insert(offer.topic) } else { taken.remove(offer.topic) }
                })) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(offer.topic.label).font(.footnote.weight(.semibold)).foregroundStyle(Color(argb: palette.muted))
                        if offer.topic == .cover {
                            MatchCover(match: match).frame(width: 80)
                        } else {
                            Text(offer.after).foregroundStyle(Color(argb: palette.ink)).lineLimit(offer.topic == .about ? 6 : 3)
                            if !offer.before.isEmpty {
                                Text("Until now: \(offer.before)").font(.footnote).foregroundStyle(Color(argb: palette.muted)).lineLimit(2)
                            }
                        }
                    }
                }
            }
            .listRowBackground(Color(argb: palette.surface))
        }
        .scrollContentBackground(.hidden)
        .background(Color(argb: palette.background))
        .overlay {
            if offers.isEmpty { Text("Everything here is already in your book.").foregroundStyle(Color(argb: palette.muted)) }
        }
        .navigationTitle(match.source)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button("Use (\(taken.count))") { onTake(offers.filter { taken.contains($0.topic) }) }.disabled(taken.isEmpty)
            }
        }
    }
}

private struct MatchCover: View {
    let match: Match
    @EnvironmentObject private var model: Model

    var body: some View {
        Sleeve(title: match.title, byline: match.byline, paint: match.paint, image: match.coverUrl) { await model.picture(match.coverUrl) }
    }
}
