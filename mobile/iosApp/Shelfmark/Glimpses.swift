import BackgroundTasks
import Shared
import UIKit
import WidgetKit

let freshening = "ch.orellbuehler.shelfmark.freshen"

extension Model {
    func followGlimpses() async {
        for await glimpse in catalog.glimpses { await show(glimpse) }
    }

    func showGlimpse() async {
        if let glimpse = try? await catalog.glimpse() { await show(glimpse) }
    }

    func freshen() async {
        planFreshening()
        try? await catalog.freshen()
        await showGlimpse()
        await schedule()
    }

    func planFreshening() {
        let request = BGAppRefreshTaskRequest(identifier: freshening)
        request.earliestBeginDate = .now.addingTimeInterval(3600)
        try? BGTaskScheduler.shared.submit(request)
    }

    private func show(_ glimpse: Glimpse) async {
        let look = glimpse.appearance
        let today = Calendar.current.startOfDay(for: .now)
        var book: Snapshot.Book?
        if let started = glimpse.book {
            let entry = started.entry
            book = Snapshot.Book(
                id: entry.id,
                title: entry.title,
                byline: entry.byline,
                text: started.text,
                detail: glimpse.detail ?? started.text,
                fraction: started.fraction,
                listens: started.listens,
                paint: entry.paint,
                cover: await cover(entry, width: 400)?.jacket(entry)
            )
        }
        let snapshot = Snapshot(
            hasAccount: glimpse.hasAccount,
            book: book,
            days: glimpse.days.enumerated().map { ahead, day in
                Snapshot.Day(
                    start: Calendar.current.date(byAdding: .day, value: ahead, to: today) ?? today,
                    time: day.time,
                    aim: day.aim,
                    part: Double(day.part),
                    row: day.row
                )
            },
            light: Snapshot.Colors(look.brightness == .dark ? look.theme.dark : look.theme.light),
            dark: Snapshot.Colors(look.brightness == .light ? look.theme.light : look.theme.dark)
        )
        guard snapshot != Snapshot.load() else { return }
        snapshot.save()
        WidgetCenter.shared.reloadAllTimelines()
    }
}

private extension Snapshot.Colors {
    init(_ palette: Palette) {
        self.init(surface: palette.surface, ink: palette.ink, muted: palette.muted, line: palette.line, accent: palette.accent)
    }
}

private extension UIImage {
    func jacket(_ entry: Entry) -> Data? {
        let space = CGSize(width: 240, height: 360)
        let scales = [space.width / size.width, space.height / size.height]
        let scale = (entry.isAudiobook ? scales.min() : scales.max()) ?? 1
        let width = size.width * scale, height = size.height * scale
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        return UIGraphicsImageRenderer(size: space, format: format).jpegData(withCompressionQuality: 0.8) { context in
            UIColor(argb: entry.paint).setFill()
            context.fill(CGRect(origin: .zero, size: space))
            draw(in: CGRect(x: (space.width - width) / 2, y: (space.height - height) / 2, width: width, height: height))
        }
    }
}
