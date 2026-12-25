import UIKit

private let knobRadius = 6.0
private let reach = 24.0
private let slop = 8.0
private let pushPage = 0.7
private let pushStrip = 1.0 / 60

public struct Selection {
    public let range: TextRange
    public let text: String
    public let areas: [CGRect]
}

private struct Found {
    let range: TextRange
    let text: String
    let shades: [Int: Shade]
}

private struct Knob {
    let edge: CGRect
    let center: CGPoint

    init(_ edge: CGRect, isStart: Bool) {
        self.edge = edge
        let distance = isStart ? -knobRadius : knobRadius
        center = edge.height == 0
            ? CGPoint(x: (isStart ? edge.maxX : edge.minX) - distance, y: edge.midY)
            : CGPoint(x: edge.midX, y: (isStart ? edge.minY : edge.maxY) + distance)
    }
}

@MainActor
final class TextSelector {
    let overlay = UIView()
    var color: UInt32 = 0x1F5FBF {
        didSet { draw() }
    }

    var onSelect: (Selection?) -> Void = { _ in }

    private(set) var isHeld = false
    var isActive: Bool {
        found != nil
    }

    private unowned let view: PagesView
    private let tint = CAShapeLayer()
    private let knobs = CAShapeLayer()

    private var found: Found?
    private var fixed: TextRange?
    private var turn = 0
    private var isBusy = false
    private var isStale = false
    private var told: [CGRect]?
    private var isMoving = false
    private var way = 0
    private var pushes = 0
    private var down = CGPoint.zero
    private var shift = CGPoint.zero
    private var finger = CGPoint.zero

    init(_ view: PagesView) {
        self.view = view
        overlay.isUserInteractionEnabled = false
        overlay.layer.zPosition = 1
        overlay.layer.addSublayer(tint)
        overlay.layer.addSublayer(knobs)
    }

    func press(at point: CGPoint) {
        guard let (page, x, y) = view.touched(point) else { return }
        clear()
        hold(point, shift: .zero)
        let current = turn
        view.query({ try $0.word(page: page, x: x, y: y) }, then: { word in
            guard let word = word ?? nil, current == self.turn else { return }
            UIImpactFeedbackGenerator(style: .medium).impactOccurred()
            self.fixed = word
            self.update(word)
        })
    }

    func grab(at point: CGPoint) {
        guard let range = found?.range, let (knob, isStart) = knob(near: point) else { return }
        let at = isStart ? range.end : range.start
        fixed = TextRange(section: range.section, start: at, end: at)
        let edge = view.fromContainer(knob.edge)
        hold(point, shift: CGPoint(x: edge.midX - point.x, y: edge.midY - point.y))
        hide()
    }

    func canGrab(at point: CGPoint) -> Bool {
        knob(near: point) != nil
    }

    private func knob(near point: CGPoint) -> (Knob, isStart: Bool)? {
        let found = [true, false].compactMap { isStart in
            edge(isStart: isStart).map { (Knob($0, isStart: isStart), isStart: isStart) }
        }
        let distance = { (knob: Knob) in
            let center = self.view.fromContainer(CGRect(origin: knob.center, size: .zero))
            return hypot(center.minX - point.x, center.minY - point.y)
        }
        return found.filter { distance($0.0) <= reach }.min { distance($0.0) < distance($1.0) }
    }

    private func hold(_ point: CGPoint, shift: CGPoint) {
        isHeld = true
        isMoving = false
        way = 0
        down = point
        self.shift = shift
    }

    func move(to point: CGPoint) {
        guard isHeld else { return }
        finger = point
        isMoving = isMoving || abs(point.x - down.x) > slop || abs(point.y - down.y) > slop
        guard isMoving else { return }
        refresh()
        let before = way
        way = view.way(at: point)
        if way != before { pushSoon() }
    }

    private func pushSoon() {
        pushes += 1
        guard way != 0 else { return }
        let current = pushes
        DispatchQueue.main.asyncAfter(deadline: .now() + (view.scrolls ? pushStrip : pushPage)) { [weak view] in
            guard let view, current == self.pushes, let range = self.found?.range else { return }
            if view.push(forward: self.way > 0, in: range.section) { self.refresh() }
            self.pushSoon()
        }
    }

    func letGo() {
        guard isHeld else { return }
        isHeld = false
        isMoving = isStale
        pushes += 1
        settle()
    }

    func tap(at point: CGPoint) -> Bool {
        guard isActive else { return false }
        if areas().contains(where: { view.fromContainer($0).contains(point) }) {
            tell()
        } else {
            clear()
        }
        return true
    }

    func clear() {
        turn += 1
        found = nil
        isHeld = false
        isBusy = false
        isStale = false
        pushes += 1
        hide()
        draw()
    }

    func refresh() {
        if let found { update(found.range) }
    }

    func settle() {
        guard isActive, !isHeld else { return }
        if !view.isStill {
            hide()
        } else if !isBusy, visible() != told {
            tell()
        }
    }

    private func update(_ range: TextRange) {
        isStale = isBusy
        guard !isBusy else { return }
        isBusy = true
        let current = turn
        let fixed = fixed ?? range
        let touched = isMoving ? view.touched(CGPoint(x: finger.x + shift.x, y: finger.y + shift.y)) : nil
        isMoving = isMoving && isHeld
        let pages = view.shownPages
        view.query({ book in
            var next = range
            if let (page, x, y) = touched {
                let wider = try book.extend(page: page, x: x, y: y, range: fixed)
                if wider.start < wider.end { next = wider }
            }
            return try Found(range: next, text: book.text(range: next), shades: pages.mapValues { try book.shade(page: $0, range: next) })
        }, then: { found in
            guard current == self.turn else { return }
            self.isBusy = false
            self.found = found ?? self.found
            self.draw()
            if self.isStale {
                self.refresh()
            } else {
                self.settle()
            }
        })
    }

    private func tell() {
        guard let found else { return }
        let areas = visible()
        told = areas
        onSelect(Selection(range: found.range, text: found.text, areas: areas))
    }

    private func hide() {
        if told != nil { onSelect(nil) }
        told = nil
    }

    private func visible() -> [CGRect] {
        areas().map { view.fromContainer($0).intersection(view.bounds) }.filter { !$0.isEmpty }
    }

    private func areas() -> [CGRect] {
        (found?.shades ?? [:]).flatMap { index, shade in shade.areas.map { view.inContainer($0, on: index) } }
    }

    private func edge(isStart: Bool) -> CGRect? {
        for (index, shade) in found?.shades ?? [:] {
            if let edge = isStart ? shade.start : shade.end { return view.inContainer(edge, on: index) }
        }
        return nil
    }

    private func draw() {
        overlay.isHidden = !isActive
        let areas = areas()
        guard let corner = areas.first?.origin else {
            tint.path = nil
            knobs.path = nil
            return
        }
        if overlay.superview !== view.container { view.container.addSubview(overlay) }
        overlay.frame.origin = corner
        let lines = CGMutablePath()
        for area in areas { lines.addRect(area.offsetBy(dx: -corner.x, dy: -corner.y)) }
        let ends = CGMutablePath()
        for isStart in [true, false] {
            guard let edge = edge(isStart: isStart) else { continue }
            let center = Knob(edge, isStart: isStart).center
            let circle = CGRect(x: center.x - knobRadius, y: center.y - knobRadius, width: 2 * knobRadius, height: 2 * knobRadius)
            ends.addRect(edge.insetBy(dx: edge.height == 0 ? 0 : -1, dy: edge.height == 0 ? -1 : 0).offsetBy(dx: -corner.x, dy: -corner.y))
            ends.addEllipse(in: circle.offsetBy(dx: -corner.x, dy: -corner.y))
        }
        tint.path = lines
        tint.fillColor = UIColor(color, alpha: 0.3).cgColor
        knobs.path = ends
        knobs.fillColor = UIColor(color).cgColor
    }
}

extension UIColor {
    convenience init(_ color: UInt32, alpha: CGFloat = 1) {
        self.init(
            red: CGFloat(color >> 16 & 0xFF) / 255,
            green: CGFloat(color >> 8 & 0xFF) / 255,
            blue: CGFloat(color & 0xFF) / 255,
            alpha: alpha
        )
    }
}
