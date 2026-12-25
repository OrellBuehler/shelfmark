import Shared
import SwiftUI

struct AudioFoldersView: View {
    private enum Goal {
        case add
        case locate(AudioFolder)
    }

    @EnvironmentObject private var model: Model
    @EnvironmentObject private var server: ServerModel
    @State private var goal: Goal?
    @State private var removes: AudioFolder?
    @State private var forgets: AudioFolder?
    @State private var problem: String?

    var body: some View {
        let folders = model.catalog.audioFolders
        let all = server.folders ?? []
        let idle = server.scanning.stage == nil
        SettingsList(title: "Audiobook folders", isReady: server.folders != nil) {
            try await folders.load()
        } content: {
            if all.isEmpty {
                Text("No folder yet. Add the folder on your server where your audiobooks are. Your files stay in place.")
            } else {
                Section {
                    DoingRow(doing: server.scanning) { folders.scanning.stop() }
                    if idle { Button("Scan all") { folders.scan(folder: nil) } }
                } footer: {
                    if server.issues > 0 {
                        Text(server.issues == 1
                            ? "1 issue found, such as a duplicate copy. Review it in Shelfmark in the browser."
                            : "\(server.issues) issues found, such as duplicate copies. Review them in Shelfmark in the browser.")
                    }
                }
            }
            ForEach(all, id: \.id) { folder in
                Section { rows(folder, idle) }
            }
        }
        .toolbar {
            Menu("Add a folder", systemImage: "plus") {
                Button("Use an existing folder") { goal = .add }
                Button("New folder inside the library") { change { try await $0.add(path: nil) } }
                    .disabled(all.contains { $0.inLibrary })
            }
            .disabled(!idle)
        }
        .sheet(isPresented: Binding(get: { goal != nil }, set: { if !$0 { goal = nil } })) {
            DirectoryView { path in
                if case let .locate(folder) = goal {
                    change { try await $0.locate(folder: folder, path: path) }
                } else {
                    change { try await $0.add(path: path) }
                }
                goal = nil
            }
        }
        .asks($removes, "Remove", \.removal) { folder in change { try await $0.remove(folder: folder) } }
        .asks($forgets, "Forget", \.forgetting) { folder in change { try await $0.forgetMissing(folder: folder) } }
        .tells($problem)
    }

    @ViewBuilder private func rows(_ folder: AudioFolder, _ idle: Bool) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(folder.name).font(.headline)
            Small(folder.inLibrary ? "Inside the library: \(folder.path)" : folder.path)
            Small(folder.facts)
            Small(folder.scanned.map { "Scanned \(ago($0.int64Value))" } ?? "Not scanned yet")
            if folder.scanFailed { Text("The last scan did not complete.").font(.footnote).foregroundStyle(.red) }
        }
        if !folder.available {
            Text("The server can't use this folder. Choose where the same files are now.")
            Button("Choose a folder") { goal = .locate(folder) }.disabled(!idle)
        }
        Toggle("Include in library", isOn: Binding(
            get: { folder.enabled },
            set: { on in change { try await $0.setEnabled(folder: folder, on: on) } }
        ))
        Toggle(isOn: Binding(
            get: { folder.managed },
            set: { on in change { try await $0.setManaged(folder: folder, on: on) } }
        )) {
            Text("Shelfmark may add files here")
            Small("Needed for audiobooks from Audible.")
        }
        if folder.missing > 0 { Button("Forget missing") { forgets = folder }.disabled(!idle) }
        Button("Scan") { model.catalog.audioFolders.scan(folder: folder) }.disabled(!idle || !folder.enabled || !folder.available)
        Button("Remove", role: .destructive) { removes = folder }.disabled(!idle)
    }

    private func change(_ action: @escaping @MainActor (AudioFolders) async throws -> String?) {
        Task { problem = try? await action(model.catalog.audioFolders) }
    }
}

private struct DirectoryView: View {
    let onUse: (String) -> Void
    @EnvironmentObject private var model: Model
    @EnvironmentObject private var server: ServerModel
    @Environment(\.dismiss) private var dismiss
    @Environment(\.colorScheme) private var scheme
    @State private var problem: String?

    var body: some View {
        let path = server.directory?.path ?? ""
        NavigationStack {
            SettingsList(title: "Choose a folder", isReady: server.directory != nil) {
                try await model.catalog.audioFolders.browse(path: nil)
            } content: {
                Section(path) {
                    if let parent = server.directory?.parent { row("Folder above", "arrow.up", parent) }
                    ForEach(server.directory?.dirs ?? [], id: \.path) { row($0.name, "folder", $0.path) }
                    if server.directory?.dirs.isEmpty == true { Small("No folders in here.") }
                }
                .textCase(nil)
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) { Button("Use this folder") { onUse(path) }.disabled(path.isEmpty) }
            }
            .tells($problem)
        }
        .tint(Color(argb: scheme.palette.accent))
    }

    private func row(_ name: String, _ icon: String, _ path: String) -> some View {
        Button { Task { problem = try? await model.catalog.audioFolders.browse(path: path) } } label: { Label(name, systemImage: icon) }
    }
}
