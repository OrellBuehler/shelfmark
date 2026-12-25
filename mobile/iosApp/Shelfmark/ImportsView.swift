import Shared
import SwiftUI

struct ImportsView: View {
    let onChoose: (Int64) -> Void
    @EnvironmentObject private var model: Model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let palette = scheme.palette
        NavigationStack {
            List(Array(model.imports.enumerated()), id: \.offset) { _, item in
                Button { if let book = item.book { onChoose(book.int64Value) } } label: { row(item) }
                    .disabled(item.book == nil)
                    .listRowBackground(Color(argb: palette.surface))
            }
            .scrollContentBackground(.hidden)
            .background(Color(argb: palette.background))
            .navigationTitle(ImportsKt.summary(imports: model.imports))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
        }
        .tint(Color(argb: palette.accent))
        .presentationDetents([.medium, .large])
    }

    private func row(_ item: Import) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(item.name).foregroundStyle(Color(argb: scheme.palette.ink)).lineLimit(2)
                if let problem = item.problem { Text(problem).font(.footnote).foregroundStyle(.red) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if item.book != nil {
                Image(systemName: "checkmark").accessibilityLabel("Added")
            } else if !item.isDone {
                if item.progress < 1 { ProgressView(value: item.progress).frame(width: 60) } else { ProgressView() }
            }
        }
    }
}
