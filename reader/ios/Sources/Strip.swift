private let step = 0.85

struct Strip {
    let height: Int
    private(set) var tops: [Int: Int] = [:]
    private(set) var bottoms: [Int: Int] = [:]

    init(height: Int) {
        self.height = height
    }

    mutating func place(_ pages: [Int: Page]) {
        if tops.isEmpty, let page = pages[0] { put(0, top: 0, page) }
        while let index = tops.keys.max(), let page = pages[index + 1], let bottom = bottoms[index] {
            put(index + 1, top: bottom, page)
        }
        while let index = tops.keys.min(), let page = pages[index - 1], let top = tops[index] {
            put(index - 1, top: top - Int(page.height), page)
        }
    }

    private mutating func put(_ index: Int, top: Int, _ page: Page) {
        tops[index] = top
        bottoms[index] = top + Int(page.height)
    }

    func index(at y: Double) -> Int? {
        tops.filter { Double($0.value) <= y }.keys.max() ?? tops.keys.min()
    }

    func missing(from: Int, offset: Double, first: Int, last: Int, isLoaded: (Int) -> Bool) -> Int? {
        var index = from
        while index <= last, Double(tops[index] ?? bottoms[index - 1] ?? 0) < offset + Double(2 * height) {
            if !isLoaded(index) { return index }
            index += 1
        }
        index = from - 1
        while index >= first, Double(bottoms[index] ?? tops[index + 1] ?? 0) > offset - Double(height) {
            if !isLoaded(index) { return index }
            index -= 1
        }
        return nil
    }

    func isNear(_ index: Int, offset: Double) -> Bool {
        guard let top = tops[index], let bottom = bottoms[index] else { return false }
        return Double(top) < offset + Double(3 * height) && Double(bottom) > offset - Double(2 * height)
    }

    func limits(first: Int, last: Int) -> (least: Double, most: Double) {
        let least = tops[first].map(Double.init) ?? -.infinity
        let most = bottoms[last].map { Double($0 - height) } ?? .infinity
        return (least, max(least, most))
    }

    func shows(_ y: Double, from offset: Double, margin: Int) -> Bool {
        y >= offset - 1 && y < offset + Double(height) * step - Double(margin)
    }

    func turned(from offset: Double, forward: Bool) -> Double {
        offset + Double(height) * (forward ? step : -step)
    }
}
