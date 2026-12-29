import AuthenticationServices
import Shared
import SwiftUI

struct SignInView: View {
    var onDone: () -> Void = {}
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette
    @Environment(\.webAuthenticationSession) private var browser
    @State private var address = ""
    @State private var name = ""
    @State private var password = ""
    @State private var code = ""
    @State private var asking = false
    @State private var recovery = false
    @State private var working = false
    @State private var problem: Problem?
    @FocusState private var focus: Field?

    private enum Field { case address, name, password, code }

    private var ready: Bool {
        !working && !address.isEmpty && !name.isEmpty && !password.isEmpty && (!asking || !code.isEmpty)
    }

    var body: some View {
        Form {
            VStack(spacing: 12) {
                Image("Bookmark")
                    .resizable()
                    .frame(width: 88, height: 88)
                    .clipShape(.rect(cornerRadius: 20))
                Text("Shelfmark").font(.title.bold())
                Text(asking ? "Your account also needs a code from your authenticator app." : "Use the address and account of your Shelfmark server.")
                    .foregroundStyle(Color(argb: palette.muted))
                    .multilineTextAlignment(.center)
            }
            .frame(maxWidth: .infinity)
            .listRowBackground(Color.clear)
            if asking {
                Section {
                    TextField(recovery ? "Recovery code" : "Code", text: $code)
                        .keyboardType(recovery ? .asciiCapable : .numberPad)
                        .textContentType(recovery ? nil : .oneTimeCode)
                        .focused($focus, equals: .code)
                        .submitLabel(.go)
                        .onSubmit(signIn)
                        .id(recovery)
                }
                .listRowBackground(Color(argb: palette.surface))
            } else {
                Section {
                    TextField("Server address", text: $address, prompt: Text(verbatim: "books.example.com"))
                        .keyboardType(.URL)
                        .textContentType(.URL)
                        .focused($focus, equals: .address)
                        .accessibilityLabel("Server address")
                        .onSubmit { focus = .name }
                    TextField("Name", text: $name)
                        .textContentType(.username)
                        .focused($focus, equals: .name)
                        .onSubmit { focus = .password }
                    SecureField("Password", text: $password)
                        .textContentType(.password)
                        .focused($focus, equals: .password)
                        .submitLabel(.go)
                        .onSubmit(signIn)
                } footer: {
                    if address.hasPrefix("http://") {
                        Text("Without https, others on the network can read your password.")
                    }
                }
                .listRowBackground(Color(argb: palette.surface))
            }
            Section {
                Button(action: signIn) {
                    if working {
                        ProgressView().frame(maxWidth: .infinity)
                    } else {
                        Text("Sign in").fontWeight(.semibold).frame(maxWidth: .infinity)
                    }
                }
                .disabled(!ready)
            } footer: {
                if let problem { Text(problem.text).foregroundStyle(.red) }
            }
            .listRowBackground(Color(argb: palette.surface))
            Section {
                if asking {
                    Button(recovery ? "Use the authenticator app" : "Use a recovery code") { ask(true, recovery: !recovery) }
                    Button("Back") { ask(false) }
                } else {
                    Button("Sign in with a passkey", action: usePasskey).disabled(address.isEmpty)
                }
            }
            .disabled(working)
            .listRowBackground(Color(argb: palette.surface))
        }
        .textInputAutocapitalization(.never)
        .autocorrectionDisabled()
        .scrollContentBackground(.hidden)
        .background(Color(argb: palette.background))
        .onAppear {
            address = model.account?.address ?? ""
            name = model.account?.name ?? ""
        }
    }

    private func signIn() {
        guard ready else { return }
        working = true
        Task {
            let found = try? await model.catalog.signIn(address: address, name: name, password: password, code: asking ? code : nil)
            working = false
            guard let found else { return onDone() }
            if found == .needsCode {
                ask(true)
            } else {
                problem = found
            }
        }
    }

    private func usePasskey() {
        working = true
        Task {
            defer { working = false }
            guard let page = try? await model.catalog.passkeyPage(address: address) else { return }
            problem = page.problem
            guard let url = page.url.flatMap(URL.init(string:)),
                  let back = try? await browser.authenticate(
                      using: url,
                      callback: .customScheme("shelfmark"),
                      preferredBrowserSession: .ephemeral,
                      additionalHeaderFields: [:]
                  ),
                  let code = URLComponents(url: back, resolvingAgainstBaseURL: false)?.queryItems?.first(where: { $0.name == "code" })?.value
            else { return }
            problem = try? await model.catalog.finishPasskey(code: code)
            if problem == nil { onDone() }
        }
    }

    private func ask(_ wanted: Bool, recovery: Bool = false) {
        asking = wanted
        self.recovery = recovery
        code = ""
        problem = nil
        focus = wanted ? .code : nil
    }
}

private extension Problem {
    var text: LocalizedStringKey {
        switch self {
        case .unreachable: "The server can't be reached. Check the address and your connection."
        case .notShelfmark: "There is no Shelfmark server at this address, or another sign-in page is in front of it."
        case .proxy: "This server leaves the sign-in to a proxy. The app doesn't support that yet."
        case .notSetUp: "This server has no account yet. Open it in a browser to set it up."
        case .wrongLogin: "Wrong name or password."
        case .needsCode: "Your account also needs a code from your authenticator app."
        case .wrongCode: "This code is wrong or was already used."
        case .tooManyTries: "Too many tries. Wait a moment and try again."
        case .outdated: "Your server is too old for this app. Update the server."
        case .signedOut: "Your sign-in has ended."
        case .failed: "The server reported an error."
        }
    }
}
