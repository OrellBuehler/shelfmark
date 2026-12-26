import Shared
import SwiftUI

struct UsersView: View {
    @EnvironmentObject private var model: Model
    @EnvironmentObject private var server: ServerModel
    @State private var adds = false
    @State private var renews: Member?
    @State private var deletes: Member?
    @State private var problem: String?

    var body: some View {
        let people = model.catalog.people
        SettingsList(title: "Users", isReady: server.members != nil) {
            try await people.loadMembers()
        } content: {
            Section {} footer: {
                Text("Admins manage the library and its users. Members can browse, read, download and keep their own shelf.")
            }
            ForEach(server.members ?? [], id: \.id) { member in
                Section { rows(member) }
            }
        }
        .toolbar {
            Button("Add a user", systemImage: "plus") { adds = true }
        }
        .sheet(isPresented: $adds) { AddUserView() }
        .sheet(isPresented: Binding(get: { renews != nil }, set: { if !$0 { renews = nil } })) {
            if let member = renews {
                PasswordView(title: "Set password", hint: "\(member.name) is signed out everywhere.", asksCurrent: false) { _, password in
                    try await people.setPassword(member: member, password: password)
                }
            }
        }
        .asks($deletes, "Delete", \.deletion) { member in change { try await $0.delete(member: member) } }
        .tells($problem)
    }

    @ViewBuilder private func rows(_ member: Member) -> some View {
        let isOwn = member.id == model.account?.user
        VStack(alignment: .leading, spacing: 2) {
            Text(member.name).font(.headline)
            Small(isOwn ? "\(member.facts) · You" : member.facts)
        }
        if !isOwn {
            Toggle("Admin", isOn: Binding(
                get: { member.isAdmin },
                set: { on in change { try await $0.setAdmin(member: member, on: on) } }
            ))
            Toggle("Can sign in", isOn: Binding(
                get: { !member.disabled },
                set: { on in change { try await $0.setDisabled(member: member, on: !on) } }
            ))
            Button("Set password") { renews = member }
            Button("Delete", role: .destructive) { deletes = member }
        }
    }

    private func change(_ action: @escaping @MainActor (People) async throws -> String?) {
        Task { problem = try? await action(model.catalog.people) }
    }
}

private struct AddUserView: View {
    @EnvironmentObject private var model: Model
    @State private var name = ""
    @State private var password = ""
    @State private var repeated = ""
    @State private var isAdmin = false

    var body: some View {
        FormSheet(title: "Add a user", isReady: !name.isEmpty && !password.isEmpty) {
            if let problem = PeopleKt.passwordProblem(password: password, repeated: repeated) { return problem }
            return try await model.catalog.people.add(name: name, password: password, isAdmin: isAdmin)
        } fields: {
            TextField("Name", text: $name)
            SecureField("Password", text: $password)
            SecureField("Repeat password", text: $repeated)
            Toggle("Admin", isOn: $isAdmin)
        }
    }
}
