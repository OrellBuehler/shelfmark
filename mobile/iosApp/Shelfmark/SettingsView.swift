import Shared
import SwiftUI

struct SettingsView: View {
    @EnvironmentObject private var model: Model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.palette) private var palette
    @State private var signsIn = false
    @State private var changes = false
    @State private var isChanged = false
    @State private var leaves: Fact?

    var body: some View {
        NavigationStack {
            SettingsList(title: "Settings", load: {
                try await model.catalog.checkServer()
                return nil
            }) {
                if model.account?.signedIn == false {
                    ConnectionNotice(problem: nil) { signsIn = true }
                        .listRowInsets(EdgeInsets())
                        .listRowBackground(Color.clear)
                }
                Section {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(model.account?.name ?? "").font(.headline)
                        Small(model.account?.address ?? "")
                    }
                    Button("Change password") { changes = true }
                    NavigationLink("Signed-in devices") { LoginsView() }
                    Button("Sign out", role: .destructive) {
                        leaves = Fact(name: "Sign out", value: "Downloaded books are removed from this phone when you sign out.")
                    }
                }
                Section("App") {
                    NavigationLink { AppearanceView() } label: { label("Appearance", "Colors, light or dark") }
                    NavigationLink { ReaderSettingsView() } label: { label("Reader", "Paper, text and how pages turn") }
                    NavigationLink { DownloadsView() } label: {
                        label("Downloads", "Books on this phone for reading without a connection")
                    }
                    if model.watch != .none, model.hasAudio {
                        NavigationLink { WatchView() } label: { label("Apple Watch", "Audiobooks for listening without your iPhone") }
                    }
                    ReminderSetting()
                }
                if model.account?.isAdmin == true {
                    Section("Library") {
                        NavigationLink { AudioFoldersView() } label: {
                            label("Audiobook folders", "Where the server finds your audiobooks")
                        }
                        NavigationLink { UsersView() } label: { label("Users", "Who can use this library") }
                    }
                }
                Section("Versions") {
                    LabeledContent("App", value: "\(version) (\(build))")
                    LabeledContent("Server", value: model.serverVersion ?? "Unknown")
                    if let server = model.serverVersion, let problem = VersionKt.versionProblem(app: version, server: server) {
                        Label {
                            Small(problem)
                        } icon: {
                            Image(systemName: "exclamationmark.triangle").foregroundStyle(.orange)
                        }
                    }
                }
            }
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
            .sheet(isPresented: $signsIn) { SignInView { signsIn = false } }
            .sheet(isPresented: $changes) {
                PasswordView(title: "Change password", hint: nil, asksCurrent: true) { current, password in
                    let problem = try await model.catalog.people.changePassword(current: current, password: password)
                    isChanged = problem == nil
                    return problem
                }
            }
            .alert("Your password is changed.", isPresented: $isChanged) {}
            .asks($leaves, "Sign out", { $0 }) { _ in
                dismiss()
                Task { try? await model.catalog.signOut() }
            }
        }
        .tint(Color(argb: palette.accent))
    }

    private var version: String { fact("CFBundleShortVersionString") }
    private var build: String { fact("CFBundleVersion") }

    private func fact(_ key: String) -> String {
        Bundle.main.object(forInfoDictionaryKey: key) as? String ?? ""
    }

    private func label(_ name: String, _ hint: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(name)
            Small(hint)
        }
    }
}

struct SettingsList<Content: View>: View {
    let title: String
    var isReady = true
    var load: () async throws -> String? = { nil }
    @ViewBuilder let content: () -> Content
    @Environment(\.palette) private var palette
    @State private var problem: String?

    var body: some View {
        List {
            Group {
                if let problem {
                    Section {
                        Text(problem)
                        Button("Try again") { Task { await refresh() } }
                    }
                }
                if isReady { content() }
            }
            .listRowBackground(Color(argb: palette.surface))
        }
        .foregroundStyle(Color(argb: palette.ink))
        .scrollContentBackground(.hidden)
        .background(Color(argb: palette.background))
        .overlay { if !isReady, problem == nil { Loading() } }
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .refreshable { await refresh() }
        .task { await refresh() }
    }

    private func refresh() async {
        problem = try? await load()
    }
}

struct Small: View {
    let text: String
    @Environment(\.palette) private var palette

    init(_ text: String) { self.text = text }

    var body: some View {
        Text(text).font(.footnote).foregroundStyle(Color(argb: palette.muted))
    }
}

struct DoingRow: View {
    let doing: ServerModel.Doing
    let onStop: () -> Void

    var body: some View {
        if let stage = doing.stage {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 6) {
                    Text(stage.title).lineLimit(1)
                    if let part = stage.part { ProgressView(value: part.doubleValue) } else { ProgressView().progressViewStyle(.linear) }
                    if !stage.detail.isEmpty { Small(stage.detail) }
                }
                Button("Cancel", action: onStop).buttonStyle(.borderless).disabled(stage.isStopping)
            }
        } else if let outcome = doing.outcome {
            Small(outcome)
        }
    }
}

struct FormSheet<Fields: View>: View {
    let title: String
    let isReady: Bool
    let onSave: () async throws -> String?
    @ViewBuilder let fields: () -> Fields
    @Environment(\.dismiss) private var dismiss
    @Environment(\.palette) private var palette
    @State private var saves = false
    @State private var problem: String?

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    fields()
                } footer: {
                    if let problem { Text(problem).foregroundStyle(.red) }
                }
                .listRowBackground(Color(argb: palette.surface))
            }
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .scrollContentBackground(.hidden)
            .background(Color(argb: palette.background))
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) { Button("Save", action: save).disabled(!isReady || saves) }
            }
        }
        .tint(Color(argb: palette.accent))
    }

    private func save() {
        saves = true
        Task {
            problem = try? await onSave()
            saves = false
            if problem == nil { dismiss() }
        }
    }
}

struct PasswordView: View {
    let title: String
    let hint: String?
    let asksCurrent: Bool
    let onSave: (String, String) async throws -> String?
    @State private var current = ""
    @State private var password = ""
    @State private var repeated = ""

    var body: some View {
        FormSheet(title: title, isReady: !password.isEmpty && !repeated.isEmpty && (!asksCurrent || !current.isEmpty)) {
            if let problem = PeopleKt.passwordProblem(password: password, repeated: repeated) { return problem }
            return try await onSave(current, password)
        } fields: {
            if let hint { Text(hint) }
            if asksCurrent { SecureField("Current password", text: $current).textContentType(.password) }
            SecureField("New password", text: $password)
            SecureField("Repeat password", text: $repeated)
        }
    }
}

private struct LoginsView: View {
    @EnvironmentObject private var model: Model
    @EnvironmentObject private var server: ServerModel
    @State private var problem: String?

    var body: some View {
        let people = model.catalog.people
        SettingsList(title: "Signed-in devices", isReady: server.logins != nil) {
            try await people.loadLogins()
        } content: {
            ForEach(server.logins ?? [], id: \.id) { login in
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(login.device).lineLimit(1)
                        Small(login.current ? "This device" : "Last active \(ago(login.lastSeen))")
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    if !login.current {
                        Button("Sign out") { Task { problem = try? await people.signOut(login: login) } }.buttonStyle(.borderless)
                    }
                }
            }
        }
        .tells($problem)
    }
}

func ago(_ time: Int64) -> String {
    Date(timeIntervalSince1970: Double(time) / 1000).formatted(.relative(presentation: .named))
}

extension View {
    func tells(_ problem: Binding<String?>) -> some View {
        alert(problem.wrappedValue ?? "", isPresented: problem.isSet()) {}
    }

    func asks<Item>(
        _ item: Binding<Item?>,
        _ answer: String,
        _ question: @escaping (Item) -> Fact,
        onConfirm: @escaping (Item) -> Void
    ) -> some View {
        alert(item.wrappedValue.map { question($0).name } ?? "", isPresented: item.isSet(), presenting: item.wrappedValue) { found in
            Button(answer, role: .destructive) { onConfirm(found) }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text(question($0).value)
        }
    }
}

private extension Binding {
    func isSet<Wrapped>() -> Binding<Bool> where Value == Wrapped? {
        Binding<Bool>(get: { wrappedValue != nil }, set: { if !$0 { wrappedValue = nil } })
    }
}
