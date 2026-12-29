import Combine
import Shared
import UIKit

private let edge = 0.3
private let largest = 6.0

@MainActor
final class SheetEngine: NSObject, ObservableObject, @preconcurrency ReaderEngine {
    @Published private(set) var place: Place?
    let selected: Selected? = nil
    let chapters: [Chapter]
    let count: Int
    let isText: Bool
    var onMiddleTap: () -> Void = {}
    var onPull: () -> Void = {}
    var onJump: () -> Void = {}
    var onMark: (String) -> Void = { _ in }
    var controller: UIViewController { host }
    var sheets: SheetEngine? { self }

    private let pages: Sheets
    private let reader: SheetReader
    private let host: SheetsController
    private var look: Look

    init(_ source: any Source, place: Place?, at: Quote?, look: Look) {
        pages = source.sheets
        chapters = source.chapters
        count = Int(source.sheets.count)
        isText = source.isText
        reader = SheetReader(source)
        self.look = look
        let start = (at?.place ?? place).map { Int(source.sheets.index(progress: $0.totalProgression)) } ?? 0
        host = SheetsController(reader: reader, count: count, index: start, paper: look.paper)
        self.place = pages.place(index: Int32(start))
        super.init()
        host.onPage = { [weak self] index in
            guard let self else { return }
            self.place = pages.place(index: Int32(index))
        }
        host.onTap = { [weak self] share in
            guard let self else { return }
            if share < edge { turn(forward: self.look.edgesForward) } else if share > 1 - edge { turn(forward: true) } else { onMiddleTap() }
        }
        if let at, let words = words(at.text) {
            Task {
                let hits = await reader.search(start, words)
                let best = hits.max { $0.snippet.before.ending(at.before) < $1.snippet.before.ending(at.before) }
                host.spot = best.map { Spot(index: start, areas: $0.areas) }
            }
        }
    }

    private func words(_ text: String) -> NSRegularExpression? {
        guard isText, text.contains(where: { !$0.isWhitespace }) else { return nil }
        let pattern = text.split(whereSeparator: \.isWhitespace)
            .map { NSRegularExpression.escapedPattern(for: String($0)) }
            .joined(separator: "\\s+")
        return try? NSRegularExpression(pattern: pattern, options: .caseInsensitive)
    }

    func turn(forward: Bool) {
        host.go(to: host.target + (forward ? 1 : -1), animated: look.slide)
    }

    func goTo(place: Place) {
        goTo(progress: place.totalProgression)
    }

    func goTo(chapter: Chapter) {
        goTo(progress: chapter.start?.doubleValue ?? 0)
    }

    func goTo(progress: Double) {
        host.go(to: Int(pages.index(progress: progress)), animated: false)
    }

    func search(_ text: String) -> AsyncStream<[Found]> {
        let (pages, chapters, reader) = (pages, chapters, reader)
        let words = words(text)
        return AsyncStream { found in
            guard let words else { return found.finish() }
            let work = Task {
                for index in 0 ..< count where !Task.isCancelled {
                    let at = pages.place(index: Int32(index)).totalProgression
                    let chapter = chapters.last { ($0.start?.doubleValue ?? 0) <= at }?.title
                    found.yield(await reader.search(index, words).map {
                        Found(
                            chapter: chapter,
                            before: $0.snippet.before,
                            text: $0.snippet.text,
                            after: $0.snippet.after,
                            progress: at,
                            spot: Spot(index: index, areas: $0.areas)
                        )
                    })
                }
                found.finish()
            }
            found.onTermination = { _ in work.cancel() }
        }
    }

    func show(_ found: Found) {
        guard let spot = found.spot as? Spot else { return }
        host.spot = spot
        host.go(to: spot.index, animated: false)
    }

    func clearFound() {
        host.spot = nil
    }

    func clearSelection() {}

    func pageEnd() async -> Place? {
        pages.end(index: Int32(host.index))
    }

    func isInLastSection() -> Bool { host.index == count - 1 }

    func draw(_: [Marking]) async {}

    func apply(look: Look) {
        self.look = look
        host.paper = look.paper
    }

    func leaves() -> Leaves {
        return { [weak self] progress in
            guard let self else { return nil }
            return leaf(progress.map { Int(self.pages.index(progress: $0)) } ?? host.index)
        }
    }

    private func leaf(_ index: Int) -> Leaf {
        Leaf(id: "\(index)", place: pages.place(index: Int32(index))) { [weak self, count] forward in
            let next = index + (forward ? 1 : -1)
            return (0 ..< count).contains(next) ? self?.leaf(next) : nil
        } picture: { [reader, look] size in
            await reader.picture(index, in: size, scale: UIScreen.main.scale, paper: look.paper)?.image
        }
    }

    func preview(at progress: Double, in window: CGSize, paper: Paper) async -> UIImage? {
        await reader.picture(Int(pages.index(progress: progress)), in: window, scale: UIScreen.main.scale, paper: paper)?.image
    }
}

private extension String {
    func ending(_ other: String) -> Int { zip(reversed(), other.reversed()).prefix { $0 == $1 }.count }
}

private struct Spot {
    let index: Int
    let areas: [CGRect]
}

private final class SheetsController: UIViewController, UICollectionViewDataSource, UICollectionViewDelegate {
    var onPage: (Int) -> Void = { _ in }
    var onTap: (Double) -> Void = { _ in }
    var paper: Paper {
        didSet { if paper != oldValue { redraw() } }
    }
    var spot: Spot? {
        didSet { visible.forEach(mark) }
    }
    private(set) var index: Int
    private(set) var target: Int
    private let reader: SheetReader
    private let count: Int
    private let layout = UICollectionViewFlowLayout()
    private lazy var list = UICollectionView(frame: .zero, collectionViewLayout: layout)
    private var visible: [SheetCell] { list.visibleCells.compactMap { $0 as? SheetCell } }
    private var pictures: [Int: Picture] = [:]
    private var drawing: Task<Void, Never>?
    private var version = 0

    init(reader: SheetReader, count: Int, index: Int, paper: Paper) {
        self.reader = reader
        self.count = count
        self.index = index
        self.paper = paper
        target = index
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        layout.scrollDirection = .horizontal
        layout.minimumLineSpacing = 0
        layout.minimumInteritemSpacing = 0
        list.isPagingEnabled = true
        list.showsHorizontalScrollIndicator = false
        list.contentInsetAdjustmentBehavior = .never
        list.backgroundColor = .clear
        list.dataSource = self
        list.delegate = self
        list.register(SheetCell.self, forCellWithReuseIdentifier: "sheet")
        list.addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tap)))
        view.addSubview(list)
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        guard view.bounds.width > 0, list.frame != view.bounds else { return }
        list.delegate = nil
        list.frame = view.bounds
        layout.itemSize = view.bounds.size
        layout.invalidateLayout()
        list.layoutIfNeeded()
        list.contentOffset = CGPoint(x: CGFloat(index) * view.bounds.width, y: 0)
        list.delegate = self
        redraw()
    }

    private func redraw() {
        version += 1
        pictures = [:]
        draw()
    }

    private func draw() {
        let window = list.bounds.size
        guard window.width > 0 else { return }
        let near = [index, index + 1, index - 1].filter { 0 ..< count ~= $0 }
        pictures = pictures.filter { near.contains($0.key) }
        drawing?.cancel()
        drawing = Task { [version, paper, scale = traitCollection.displayScale] in
            for page in near where pictures[page] == nil && !Task.isCancelled {
                let picture = await reader.picture(page, in: window, scale: scale, paper: paper)
                guard version == self.version, abs(page - index) <= 1 else { continue }
                pictures[page] = picture
                if let picture { visible.first { $0.index == page }?.show(picture, paper) }
            }
        }
    }

    func go(to next: Int, animated: Bool) {
        target = min(max(next, 0), count - 1)
        guard list.bounds.width > 0 else { return move(to: target) }
        visible.forEach { $0.reset() }
        list.setContentOffset(CGPoint(x: CGFloat(target) * list.bounds.width, y: 0), animated: animated)
    }

    private func move(to next: Int) {
        guard next != index, 0 ..< count ~= next else { return }
        index = next
        if list.isDragging || list.isDecelerating { target = next }
        draw()
        onPage(next)
    }

    private func fill(_ cell: SheetCell) {
        if let picture = pictures[cell.index] { cell.show(picture, paper) }
        mark(cell)
    }

    private func mark(_ cell: SheetCell) {
        cell.mark(spot?.index == cell.index ? spot?.areas ?? [] : [])
    }

    @objc private func tap(_ tap: UITapGestureRecognizer) {
        onTap(tap.location(in: view).x / view.bounds.width)
    }

    func collectionView(_: UICollectionView, numberOfItemsInSection _: Int) -> Int { count }

    func collectionView(_ list: UICollectionView, cellForItemAt path: IndexPath) -> UICollectionViewCell {
        let cell = list.dequeueReusableCell(withReuseIdentifier: "sheet", for: path)
        if let cell = cell as? SheetCell {
            cell.prepare(path.item, reader)
            fill(cell)
        }
        return cell
    }

    func collectionView(_: UICollectionView, willDisplay cell: UICollectionViewCell, forItemAt _: IndexPath) {
        if let cell = cell as? SheetCell { fill(cell) }
    }

    func scrollViewDidScroll(_ list: UIScrollView) {
        guard list.bounds.width > 0 else { return }
        move(to: Int((list.contentOffset.x / list.bounds.width).rounded()))
    }

    func scrollViewWillBeginDragging(_: UIScrollView) {
        target = index
    }

    func collectionView(_: UICollectionView, didEndDisplaying cell: UICollectionViewCell, forItemAt _: IndexPath) {
        (cell as? SheetCell)?.reset()
    }
}

private final class SheetCell: UICollectionViewCell, UIScrollViewDelegate {
    private(set) var index = 0
    private let zoomer = UIScrollView()
    private let page = UIImageView()
    private let detail = UIImageView()
    private let marks = CAShapeLayer()
    private var reader: SheetReader?
    private var paper = Paper.light
    private var areas: [CGRect] = []
    private var sharpening: Task<Void, Never>?

    override init(frame: CGRect) {
        super.init(frame: frame)
        zoomer.delegate = self
        zoomer.maximumZoomScale = largest
        zoomer.showsHorizontalScrollIndicator = false
        zoomer.showsVerticalScrollIndicator = false
        zoomer.contentInsetAdjustmentBehavior = .never
        marks.fillColor = UIColor(red: 0.96, green: 0.72, blue: 0.24, alpha: 0.5).cgColor
        page.addSubview(detail)
        page.layer.addSublayer(marks)
        page.accessibilityTraits = .image
        zoomer.addSubview(page)
        contentView.addSubview(zoomer)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { nil }

    func prepare(_ index: Int, _ reader: SheetReader) {
        self.index = index
        self.reader = reader
        page.accessibilityLabel = "Page \(index + 1)"
        page.image = nil
        page.isAccessibilityElement = false
    }

    func show(_ picture: Picture, _ paper: Paper) {
        reset()
        self.paper = paper
        page.image = picture.image
        page.isAccessibilityElement = true
        page.bounds.size = picture.page
        zoomer.contentSize = picture.page
        center()
        drawMarks()
    }

    func mark(_ areas: [CGRect]) {
        self.areas = areas
        drawMarks()
    }

    func reset() {
        sharpening?.cancel()
        zoomer.zoomScale = 1
        detail.image = nil
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        zoomer.frame = contentView.bounds
        center()
    }

    private func drawMarks() {
        let size = page.bounds.size
        let path = CGMutablePath()
        for area in areas { path.addRect(area.applying(CGAffineTransform(scaleX: size.width, y: size.height))) }
        marks.path = path
    }

    private func center() {
        let (window, content) = (contentView.bounds.size, zoomer.contentSize)
        page.center = CGPoint(x: max(window.width, content.width) / 2, y: max(window.height, content.height) / 2)
    }

    private func sharpen() {
        sharpening?.cancel()
        guard zoomer.zoomScale > 1, page.image != nil, let reader else {
            detail.image = nil
            return
        }
        let area = zoomer.convert(zoomer.bounds, to: page).intersection(page.bounds)
        let zoom = CGAffineTransform(scaleX: zoomer.zoomScale, y: zoomer.zoomScale)
        sharpening = Task { [index, paper, size = page.bounds.size.applying(zoom), scale = traitCollection.displayScale] in
            let sharp = await reader.part(index, page: size, area: area.applying(zoom), scale: scale, paper: paper)
            guard let sharp, !Task.isCancelled else { return }
            detail.frame = area
            detail.image = sharp
        }
    }

    func viewForZooming(in _: UIScrollView) -> UIView? { page }

    func scrollViewDidZoom(_: UIScrollView) { center() }

    func scrollViewDidEndZooming(_: UIScrollView, with _: UIView?, atScale _: CGFloat) { sharpen() }

    func scrollViewDidEndDecelerating(_: UIScrollView) { sharpen() }

    func scrollViewDidEndDragging(_: UIScrollView, willDecelerate slides: Bool) {
        if !slides { sharpen() }
    }
}
