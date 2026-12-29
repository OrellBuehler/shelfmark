import Shared
import SwiftUI

struct DevicesView: View {
    let onSignIn: () -> Void
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette
    @State private var problem: Problem?

    var body: some View {
        NavigationStack {
            List {
                if problem != nil || model.account?.signedIn == false {
                    ConnectionNotice(problem: problem, onSignIn: onSignIn)
                        .listRowInsets(EdgeInsets())
                        .listRowBackground(Color.clear)
                }
                ForEach(model.readers ?? [], id: \.target) { reader in
                    ReaderSection(reader: reader, parcels: model.parcels.filter { $0.target == reader.target })
                }
                .listRowBackground(Color(argb: palette.surface))
            }
            .scrollContentBackground(.hidden)
            .background(Color(argb: palette.background))
            .overlay {
                if model.readers == nil, problem == nil {
                    Loading()
                } else if model.readers?.isEmpty == true {
                    Text("No e-reader yet. Add your Kindle or KOReader device in Shelfmark in the browser, under Devices. "
                        + "Then you can send books to it from here.")
                        .foregroundStyle(Color(argb: palette.muted))
                        .multilineTextAlignment(.center)
                        .padding(24)
                }
            }
            .navigationTitle("Devices")
            .refreshable { await refresh() }
            .task { await refresh() }
            .navigationDestination(for: String.self) { FilesView(target: $0) }
            .navigationDestination(for: Sent.self) { SentView(target: $0.target) }
        }
    }

    private func refresh() async {
        problem = try? await model.catalog.devices.refresh()
    }
}

private struct Sent: Hashable {
    let target: String
}

private struct ReaderSection: View {
    let reader: EReader
    let parcels: [Parcel]
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette
    @State private var fails = false

    var body: some View {
        let muted = Color(argb: palette.muted)
        let open = parcels.filter { $0.state != .there && $0.state != .gone }
        Section {
            ForEach(reader.facts, id: \.name) { fact in
                LabeledContent(fact.name) { Text(fact.value).foregroundStyle(muted) }
            }
            Toggle(isOn: Binding(get: { reader.auto }, set: { on in change { try await $0.setAuto(reader: reader, on: on) } })) {
                Text("Send automatically")
                if reader.auto { Text(reader.sends).font(.footnote).foregroundStyle(muted) }
            }
            if reader.removesFinished {
                Toggle(isOn: Binding(
                    get: { reader.removeFinished },
                    set: { on in change { try await $0.setRemoveFinished(reader: reader, on: on) } }
                )) {
                    Text("Remove finished books")
                    Text("Books you have finished are deleted from the device at its next sync.").font(.footnote).foregroundStyle(muted)
                }
            }
            if let files = reader.files?.intValue {
                NavigationLink(value: reader.target) { Text(files == 1 ? "1 file on the device" : "\(files) files on the device") }
            }
            ForEach(open, id: \.bookId) { DeliveryRow(name: $0.title, parcel: $0) }
            if open.count < parcels.count {
                NavigationLink(value: Sent(target: reader.target)) {
                    Text(parcels.count == 1 ? "Show 1 sent book" : "Show all \(parcels.count) sent books")
                }
            }
        } header: {
            VStack(alignment: .leading, spacing: 2) {
                Text(reader.name)
                    .font(.headline)
                    .foregroundStyle(Color(argb: palette.ink))
                    .accessibilityAddTraits(.isHeader)
                Text(seen).font(.footnote).foregroundStyle(muted)
            }
            .textCase(nil)
            .padding(.bottom, 4)
        }
        .foregroundStyle(Color(argb: palette.ink))
        .alert("Not saved. The server can't be reached.", isPresented: $fails) {}
    }

    private var seen: String {
        if reader.isEmail { return "Kindle email" }
        guard let seen = reader.lastSeen?.doubleValue else { return "Never connected" }
        return "Last connected \(Date(timeIntervalSince1970: seen / 1000).formatted(.relative(presentation: .named)))"
    }

    private func change(_ action: @escaping @MainActor (Devices) async throws -> Problem?) {
        Task { fails = (try? await action(model.catalog.devices)) != nil }
    }
}

struct DeliveryRow: View {
    let name: String
    let parcel: Parcel
    var byline = ""
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette
    @State private var moves = false
    @State private var fails = false

    var body: some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(name).foregroundStyle(Color(argb: palette.ink)).lineLimit(1)
                if !byline.isEmpty { Text(byline).font(.footnote).foregroundStyle(Color(argb: palette.muted)).lineLimit(1) }
                Text(parcel.text)
                    .font(.footnote)
                    .foregroundStyle(parcel.state == .failed ? .red : Color(argb: palette.muted))
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            Button(parcel.state.label) {
                moves = true
                Task {
                    fails = (try? await model.catalog.devices.move(parcel: parcel)) != nil
                    moves = false
                }
            }
            .buttonStyle(.borderless)
            .disabled(moves)
        }
        .alert("Not saved. The server can't be reached.", isPresented: $fails) {}
    }
}

private struct SentView: View {
    let target: String
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette
    @State private var search = ""

    var body: some View {
        let shown = model.catalog.devices.sent(target: target, search: search, all: model.parcels)
        List {
            ForEach(shown, id: \.bookId) { DeliveryRow(name: $0.title, parcel: $0, byline: $0.byline) }
                .listRowBackground(Color(argb: palette.surface))
        }
        .scrollContentBackground(.hidden)
        .background(Color(argb: palette.background))
        .overlay {
            if shown.isEmpty {
                Text(search.isEmpty ? "No sent books." : "Nothing found.").foregroundStyle(Color(argb: palette.muted))
            }
        }
        .navigationTitle("Sent books")
        .navigationBarTitleDisplayMode(.inline)
        .searchable(text: $search, placement: .navigationBarDrawer(displayMode: .always))
        .autocorrectionDisabled()
    }
}

private struct FilesView: View {
    let target: String
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette
    @State private var search = ""
    @State private var onlyUnknown = false
    @State private var picked: Set<String> = []
    @State private var asks = false
    @State private var fails = false

    var body: some View {
        let folder = model.folder?.target == target ? model.folder : nil
        let shown = folder?.find(search: search, unknown: onlyUnknown)
        let chosen = (shown ?? []).filter { picked.contains($0.path) }
        let leaving = chosen.filter { $0.removing }
        let staying = chosen.filter { !$0.removing }
        let removal = model.catalog.devices.removal(files: staying)
        List(selection: $picked) {
            Section {
                ForEach(shown ?? [], id: \.path) { row($0) }
            } footer: {
                if folder?.isCut == true { Text("The device has more files than it reports.") }
            }
            .listRowBackground(Color(argb: palette.surface))
        }
        .environment(\.editMode, .constant(.active))
        .scrollContentBackground(.hidden)
        .background(Color(argb: palette.background))
        .overlay {
            if shown == nil, folder?.problem == nil {
                Loading()
            } else if shown?.isEmpty == true {
                Text(search.isEmpty ? "No files on the device." : "Nothing found.").foregroundStyle(Color(argb: palette.muted))
            }
        }
        .navigationTitle("Files on the device")
        .navigationBarTitleDisplayMode(.inline)
        .searchable(text: $search, placement: .navigationBarDrawer(displayMode: .always))
        .autocorrectionDisabled()
        .toolbarVisibility(chosen.isEmpty ? .automatic : .hidden, for: .tabBar)
        .toolbar { tools(leaving: leaving, staying: staying) }
        .alert(removal.name, isPresented: $asks) {
            Button("Remove", role: .destructive) { move(staying, true) }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text(removal.value)
        }
        .alert("The server can't be reached.", isPresented: $fails) {}
        .task { fails = (try? await model.catalog.devices.open(target: target)) != nil }
    }

    @ToolbarContentBuilder private func tools(leaving: [DeviceFile], staying: [DeviceFile]) -> some ToolbarContent {
        ToolbarItem(placement: .topBarTrailing) {
            Menu("Filter", systemImage: "line.3.horizontal.decrease") { Toggle("Not in your library", isOn: $onlyUnknown) }
        }
        ToolbarItemGroup(placement: .bottomBar) {
            if !leaving.isEmpty {
                Button("Keep (\(leaving.count))") { move(leaving, false) }
            }
            Spacer()
            if !staying.isEmpty {
                Button("Remove (\(staying.count))") { asks = true }
            }
        }
    }

    private func row(_ file: DeviceFile) -> some View {
        let muted = Color(argb: palette.muted)
        return VStack(alignment: .leading, spacing: 2) {
            Text(file.name).foregroundStyle(Color(argb: palette.ink))
            Text(file.facts).font(.footnote).foregroundStyle(muted).truncationMode(.middle)
            Text(file.state).font(.footnote).foregroundStyle(file.removing ? .red : muted)
        }
        .lineLimit(1)
        .accessibilityElement(children: .combine)
    }

    private func move(_ files: [DeviceFile], _ on: Bool) {
        picked.subtract(files.map(\.path))
        Task { fails = (try? await model.catalog.devices.setRemoving(target: target, files: files, on: on)) != nil }
    }
}
