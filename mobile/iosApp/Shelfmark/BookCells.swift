import Shared
import SwiftUI

struct Heading: View {
    let title: String
    var hint: String?
    @Environment(\.palette) private var palette

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title)
                .font(.headline)
                .foregroundStyle(Color(argb: palette.ink))
                .accessibilityAddTraits(.isHeader)
            if let hint { Muted(text: hint) }
        }
    }
}

struct Muted: View {
    let text: String
    @Environment(\.palette) private var palette

    var body: some View {
        Text(text)
            .font(.footnote)
            .foregroundStyle(Color(argb: palette.muted))
    }
}

struct Panel<Content: View>: View {
    @ViewBuilder let content: Content
    @Environment(\.palette) private var palette

    var body: some View {
        VStack(alignment: .leading, spacing: 0) { content }
            .foregroundStyle(Color(argb: palette.ink))
            .frame(maxWidth: 520, alignment: .leading)
            .padding(16)
            .frame(maxWidth: .infinity)
            .background(Color(argb: palette.surface), in: .rect(cornerRadius: 20))
    }
}

struct Strip<Content: View>: View {
    let title: String
    var hint: String?
    let onAll: (() -> Void)?
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                Heading(title: title, hint: hint).frame(maxWidth: .infinity, alignment: .leading)
                if let onAll {
                    Button("See all", action: onAll)
                        .font(.subheadline)
                        .accessibilityLabel("See all: \(title)")
                }
            }
            .padding(.horizontal)
            ScrollView(.horizontal) {
                LazyHStack(alignment: .top, spacing: 14) { content }
                    .padding(.horizontal)
            }
            .scrollIndicators(.hidden)
            .fixedSize(horizontal: false, vertical: true)
        }
    }
}

struct BooksGrid: View {
    let entries: [Entry]
    var numbered = false
    @EnvironmentObject private var model: Model

    var body: some View {
        if model.isList {
            LazyVStack(spacing: 14) {
                ForEach(entries, id: \.id) { entry in
                    NavigationLink(value: Route.book(entry.id)) { BookLine(entry: entry) }
                        .buttonStyle(.plain)
                }
            }
        } else {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 104), spacing: 14, alignment: .top)], spacing: 20) {
                ForEach(entries, id: \.id) { BookLink(entry: $0, numbered: numbered) }
            }
        }
    }
}

struct BookLink: View {
    let entry: Entry
    var numbered = false

    var body: some View {
        NavigationLink(value: Route.book(entry.id)) { BookCell(entry: entry, numbered: numbered) }
            .buttonStyle(.plain)
    }
}

private struct BookCell: View {
    let entry: Entry
    let numbered: Bool
    @Environment(\.palette) private var palette

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            CoverView(entry: entry)
                .overlay(alignment: .bottomTrailing) { Signs(entry: entry).padding(6) }
                .padding(.bottom, 4)
            Text(entry.title)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Color(argb: palette.ink))
            Text(numbered ? entry.place ?? entry.byline : entry.byline)
                .font(.caption)
                .foregroundStyle(Color(argb: palette.muted))
        }
        .lineLimit(1)
        .contentShape(.rect)
    }
}

struct BookLine: View {
    let entry: Entry
    @Environment(\.palette) private var palette

    var body: some View {
        let time = entry.playable ? entry.audio.map { StatsKt.duration(seconds: $0.durationMs / 1000) } : nil
        let facts = [entry.place, time, entry.state?.label].compactMap { $0 }
        HStack(spacing: 14) {
            CoverView(entry: entry, titled: false).frame(width: 48)
            VStack(alignment: .leading, spacing: 2) {
                Text(entry.title)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(Color(argb: palette.ink))
                Text(entry.byline)
                    .font(.caption)
                    .foregroundStyle(Color(argb: palette.muted))
                if !facts.isEmpty {
                    Text(facts.joined(separator: " · "))
                        .font(.caption)
                        .foregroundStyle(Color(argb: palette.muted))
                }
            }
            .lineLimit(1)
            .frame(maxWidth: .infinity, alignment: .leading)
            Signs(entry: entry)
        }
        .contentShape(.rect)
    }
}

private struct Signs: View {
    let entry: Entry
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette

    var body: some View {
        let progress = model.progress(of: entry.id) ?? model.progress(of: entry.audioKey)
        HStack(spacing: 4) {
            if entry.playable {
                Image(systemName: "headphones")
                    .font(.caption2.bold())
                    .foregroundStyle(.white)
                    .frame(width: 24, height: 24)
                    .background(.black.opacity(0.55), in: .circle)
                    .accessibilityLabel("Audiobook")
            }
            if model.carried.state(entry: entry) == .there {
                Image(systemName: "applewatch")
                    .font(.caption2.bold())
                    .foregroundStyle(Color(argb: palette.onAccent))
                    .frame(width: 24, height: 24)
                    .background(Color(argb: palette.accent), in: .circle)
                    .accessibilityLabel("On your watch")
            }
            if progress != nil || entry.file != nil || (entry.isAudiobook && entry.audioSaved) {
                ZStack {
                    if let progress {
                        Circle()
                            .trim(from: 0, to: max(progress, 0.05))
                            .stroke(Color(argb: palette.onAccent), lineWidth: 2)
                            .rotationEffect(.degrees(-90))
                            .padding(5)
                    } else {
                        Image(systemName: "arrow.down")
                            .font(.caption2.bold())
                            .foregroundStyle(Color(argb: palette.onAccent))
                            .accessibilityLabel("Downloaded")
                    }
                }
                .frame(width: 24, height: 24)
                .background(Color(argb: palette.accent), in: .circle)
            }
        }
    }
}

struct LayoutButton: View {
    @EnvironmentObject private var model: Model

    var body: some View {
        Button(
            model.isList ? "Show covers" : "Show as a list",
            systemImage: model.isList ? "square.grid.2x2" : "list.bullet"
        ) { model.catalog.showList(on: !model.isList) }
    }
}
