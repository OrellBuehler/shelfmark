private let step = 0.85

extension Page {
    func length(along axis: ScrollDirection) -> Int {
        Int(axis == .down ? height : width)
    }
}

struct Spot: Equatable {
    let index: Int
    let x: Double
    let y: Double
}

struct Strip {
    let length: Int
    let axis: ScrollDirection
    private(set) var tops: [Int: Int] = [:]
    private(set) var bottoms: [Int: Int] = [:]

    init(length: Int, axis: ScrollDirection = .down) {
        self.length = length
        self.axis = axis
    }

    mutating func place(_ pages: [Int: Page]) {
        if tops.isEmpty, let page = pages[0] { put(0, top: 0, page) }
        while let index = tops.keys.max(), let page = pages[index + 1], let bottom = bottoms[index] {
            put(index + 1, top: bottom, page)
        }
        while let index = tops.keys.min(), let page = pages[index - 1], let top = tops[index] {
            put(index - 1, top: top - page.length(along: axis), page)
        }
    }

    private mutating func put(_ index: Int, top: Int, _ page: Page) {
        tops[index] = top
        bottoms[index] = top + page.length(along: axis)
    }

    func index(at y: Double) -> Int? {
        tops.filter { Double($0.value) <= y }.keys.max() ?? tops.keys.min()
    }

    func isPlaced(_ y: Double, first: Int, last: Int) -> Bool {
        guard let highest = tops.min(by: { $0.key < $1.key }), let lowest = bottoms.max(by: { $0.key < $1.key }) else { return false }
        return (highest.key <= first || Double(highest.value) <= y) && (lowest.key >= last || Double(lowest.value) > y)
    }

    func spot(x: Double, y: Double, from offset: Double) -> Spot? {
        switch axis {
        case .down: line(at: y, across: x, from: offset)
        case .right: line(at: x, across: y, from: offset)
        case .left: line(at: Double(length) - x, across: y, from: offset)
        }
    }

    func line(at along: Double, across: Double = 0, from offset: Double) -> Spot? {
        guard let index = index(at: offset + along), let top = tops[index], let bottom = bottoms[index] else { return nil }
        let end = Double(bottom - top - 1)
        let at = min(max(offset + along - Double(top), 0), end)
        return switch axis {
        case .down: Spot(index: index, x: across, y: at)
        case .right: Spot(index: index, x: at, y: across)
        case .left: Spot(index: index, x: end - at, y: across)
        }
    }

    func missing(from: Int, offset: Double, first: Int, last: Int, isLoaded: (Int) -> Bool) -> Int? {
        var index = from
        while index <= last, Double(tops[index] ?? bottoms[index - 1] ?? 0) < offset + Double(2 * length) {
            if !isLoaded(index) { return index }
            index += 1
        }
        index = from - 1
        while index >= first, Double(bottoms[index] ?? tops[index + 1] ?? 0) > offset - Double(length) {
            if !isLoaded(index) { return index }
            index -= 1
        }
        return nil
    }

    func isNear(_ index: Int, offset: Double) -> Bool {
        guard let top = tops[index], let bottom = bottoms[index] else { return false }
        return Double(top) < offset + Double(3 * length) && Double(bottom) > offset - Double(2 * length)
    }

    func limits(first: Int, last: Int) -> (least: Double, most: Double) {
        let least = tops[first].map(Double.init) ?? -.infinity
        let most = bottoms[last].map { Double($0 - length) } ?? .infinity
        return (least, max(least, most))
    }

    func shows(_ y: Double, from offset: Double, margin: Int) -> Bool {
        y >= offset - 1 && y < offset + Double(length) * step - Double(margin)
    }

    func turned(from offset: Double, forward: Bool) -> Double {
        offset + Double(length) * (forward ? step : -step)
    }
}
