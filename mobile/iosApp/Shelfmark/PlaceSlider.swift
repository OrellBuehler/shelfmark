import SwiftUI

struct PlaceSlider: View {
    let place: Double
    let marks: [Double]
    let dots: [(place: Double, color: Color)]
    let onSlide: (Double) -> Void
    let onEnd: (Double) -> Void

    var body: some View {
        GeometryReader { area in
            let width = area.size.width
            ZStack(alignment: .leading) {
                Rectangle().fill(.tint).opacity(0.2)
                Rectangle().fill(.tint).frame(width: width * place)
                ForEach(marks, id: \.self) { mark in
                    Rectangle().fill(.background).frame(width: 2).offset(x: width * mark - 1)
                }
            }
            .frame(height: 12)
            .clipShape(.capsule)
            .overlay(alignment: .leading) {
                Capsule().fill(.tint).frame(width: 4, height: 28).offset(x: width * place - 2)
            }
            .overlay(alignment: .topLeading) {
                ForEach(Array(dots.enumerated()), id: \.offset) { _, dot in
                    Circle().fill(dot.color).frame(width: 6, height: 6).offset(x: width * dot.place - 3, y: -9)
                }
            }
            .frame(maxHeight: .infinity)
            .contentShape(.rect)
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { onSlide(min(max($0.location.x / width, 0), 1)) }
                    .onEnded { onEnd(min(max($0.location.x / width, 0), 1)) }
            )
        }
        .frame(height: 32)
        .accessibilityRepresentation {
            Slider(value: Binding(get: { place }, set: onEnd)) { Text("Place in the book") }
        }
    }
}
