import CarPlay
import Combine
import Shared
import UIKit

final class CarScene: UIResponder, CPTemplateApplicationSceneDelegate {
    private var screen: CarScreen?

    func templateApplicationScene(_ scene: CPTemplateApplicationScene, didConnect controller: CPInterfaceController) {
        screen = CarScreen(controller)
    }

    func templateApplicationScene(_ scene: CPTemplateApplicationScene, didDisconnectInterfaceController controller: CPInterfaceController) {
        screen?.close()
        screen = nil
    }
}

@MainActor
private final class CarScreen: NSObject, @preconcurrency CPNowPlayingTemplateObserver {
    private struct Now: Equatable {
        let id: Int64
        let hasChapters: Bool
    }

    private let model = Model.shared
    private let controller: CPInterfaceController
    private let pages: [CarTab: CPListTemplate]
    private let bar: CPTabBarTemplate
    private var covers: [String: UIImage] = [:]
    private var listing: Task<Void, Never>?
    private var painting: Task<Void, Never>?
    private var events: Set<AnyCancellable> = []

    init(_ controller: CPInterfaceController) {
        self.controller = controller
        pages = Dictionary(uniqueKeysWithValues: CarTab.allCases.map { tab in
            let page = CPListTemplate(title: tab.label, sections: [])
            page.tabTitle = tab.label
            page.tabImage = UIImage(systemName: tab.icon)
            return (tab, page)
        })
        bar = CPTabBarTemplate(templates: [pages[.all]].compactMap { $0 })
        super.init()
        controller.setRootTemplate(bar, animated: false, completion: nil)
        let template = CPNowPlayingTemplate.shared
        template.add(self)
        template.upNextTitle = "Chapters"
        template.updateNowPlayingButtons([CPNowPlayingPlaybackRateButton { [model] _ in
            if let now = model.speaker.playing { model.catalog.player.setSpeed(speed: now.nextSpeed) }
        }])
        model.speaker.$playing
            .map { $0.map { Now(id: $0.entry.id, hasChapters: !$0.sections.isEmpty) } }
            .removeDuplicates()
            .sink { [weak self] in self?.mark($0) }
            .store(in: &events)
        model.speaker.$problem.dropFirst().compactMap { $0 }.sink { [weak self] _ in self?.warn() }.store(in: &events)
        listing = Task { [weak self, model] in
            for await library in model.catalog.car.changes { self?.show(library) }
        }
        Task { await model.refresh() }
    }

    func close() {
        listing?.cancel()
        painting?.cancel()
        events = []
        CPNowPlayingTemplate.shared.remove(self)
    }

    func nowPlayingTemplateUpNextButtonTapped(_ template: CPNowPlayingTemplate) {
        guard let now = model.speaker.playing else { return }
        let items = now.chapters(most: Int32(CPListTemplate.maximumItemCount)).map { chapter in
            let item = CPListItem(text: chapter.title, detailText: StatsKt.duration(seconds: (chapter.end - chapter.start) / 1000))
            item.isPlaying = chapter.index == now.section?.index
            item.handler = { [weak self] _, done in
                self?.model.catalog.player.seek(position: chapter.start)
                self?.model.catalog.player.play()
                self?.controller.popTemplate(animated: true) { _, _ in done() }
            }
            return item
        }
        controller.pushTemplate(CPListTemplate(title: "Chapters", sections: [CPListSection(items: items)]), animated: true, completion: nil)
    }

    private func show(_ library: CarLibrary?) {
        for (tab, page) in pages {
            page.emptyViewTitleVariants = [model.catalog.account.value == nil ? "Not signed in" : library == nil ? "Loading" : "No audiobooks yet"]
            page.updateSections(library.map { sections(tab, of: $0) } ?? [])
        }
        let tabs = library?.tabs ?? []
        let templates = (tabs.isEmpty ? [.all] : tabs).compactMap { pages[$0] }
        if bar.templates != templates { bar.updateTemplates(templates) }
        paint()
    }

    private func sections(_ tab: CarTab, of library: CarLibrary) -> [CPListSection] {
        let most = CPListTemplate.maximumItemCount
        guard tab != .authors else { return [CPListSection(items: library.authors.prefix(most).map(item))] }
        let rides = library.rides(tab: tab).prefix(most)
        let letters = Dictionary(grouping: rides) { $0.letter }
        guard tab == .all, rides.count > 20, letters.count <= CPListTemplate.maximumSectionCount else {
            return [CPListSection(items: rides.map(item))]
        }
        return letters.keys.sorted().map { letter in
            CPListSection(items: (letters[letter] ?? []).map(item), header: letter, sectionIndexTitle: letter)
        }
    }

    private func item(_ author: CarAuthor) -> CPListItem {
        let item = CPListItem(text: author.name, detailText: author.text)
        item.accessoryType = .disclosureIndicator
        item.handler = { [weak self] _, done in
            guard let self else { return done() }
            let items = author.rides.prefix(CPListTemplate.maximumItemCount).map(self.item)
            let page = CPListTemplate(title: author.name, sections: [CPListSection(items: items)])
            controller.pushTemplate(page, animated: true) { [weak self] _, _ in
                self?.paint()
                done()
            }
        }
        return item
    }

    private func item(_ ride: Ride) -> CPListItem {
        let entry = ride.entry
        let item = CPListItem(text: entry.title, detailText: ride.text, image: covers[key(entry)] ?? picture(nil, of: entry))
        item.playbackProgress = ride.fraction
        item.isPlaying = entry.id == model.speaker.playing?.entry.id
        item.handler = { [weak self] _, done in self?.play(entry, done) }
        item.userInfo = entry
        return item
    }

    private func play(_ entry: Entry, _ done: @escaping () -> Void) {
        model.catalog.player.open(entry: entry, at: nil)
        let template = CPNowPlayingTemplate.shared
        guard !controller.templates.contains(template) else { return done() }
        controller.pushTemplate(template, animated: true) { _, _ in done() }
    }

    private func mark(_ now: Now?) {
        CPNowPlayingTemplate.shared.isUpNextButtonEnabled = now?.hasChapters == true
        for (item, entry) in books { item.isPlaying = entry.id == now?.id }
    }

    private func warn() {
        let alert = CPAlertTemplate(
            titleVariants: ["This audiobook can't be played right now.", "Can't be played right now"],
            actions: [CPAlertAction(title: "OK", style: .cancel) { [weak self] _ in
                self?.model.catalog.player.dismiss()
                self?.controller.dismissTemplate(animated: true, completion: nil)
            }]
        )
        let present = { [controller] in controller.presentTemplate(alert, animated: true, completion: nil) }
        guard controller.templates.count > 1 else { return present() }
        controller.popToRootTemplate(animated: false) { _, _ in present() }
    }

    private var books: [(CPListItem, Entry)] {
        let open = controller.templates.compactMap { $0 as? CPListTemplate }
        return (pages.values + open).flatMap(\.sections).flatMap(\.items).compactMap { item in
            guard let item = item as? CPListItem, let entry = item.userInfo as? Entry else { return nil }
            return (item, entry)
        }
    }

    private func paint() {
        painting?.cancel()
        painting = Task { [weak self] in
            for (item, entry) in self?.books ?? [] where entry.pictured {
                guard let self, !Task.isCancelled else { return }
                let key = self.key(entry)
                if covers[key] == nil, let cover = await model.cover(entry, width: 400) { covers[key] = picture(cover, of: entry) }
                if let cover = covers[key], item.image !== cover { item.setImage(cover) }
            }
        }
    }

    private func key(_ entry: Entry) -> String { model.key(entry, 400) }

    private func picture(_ cover: UIImage?, of entry: Entry) -> UIImage {
        let size = CPListItem.maximumImageSize
        let format = UIGraphicsImageRendererFormat()
        format.scale = controller.carTraitCollection.displayScale
        return UIGraphicsImageRenderer(size: size, format: format).image { context in
            UIColor(argb: entry.paint).setFill()
            context.fill(CGRect(origin: .zero, size: size))
            guard let cover else { return }
            let scale = min(size.width / cover.size.width, size.height / cover.size.height)
            let fit = CGSize(width: cover.size.width * scale, height: cover.size.height * scale)
            cover.draw(in: CGRect(origin: CGPoint(x: (size.width - fit.width) / 2, y: (size.height - fit.height) / 2), size: fit))
        }
    }
}

private extension CarTab {
    var icon: String {
        switch self {
        case .started: "play.circle"
        case .all: "headphones"
        case .authors: "person"
        case .saved: "arrow.down.circle"
        }
    }
}
