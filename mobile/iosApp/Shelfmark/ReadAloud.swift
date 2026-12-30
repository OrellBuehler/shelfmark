import Combine
import Foundation
import MediaPlayer
import Shared
import ShelfmarkReader
import SwiftUI

enum Speech { case off, paused, playing }

@MainActor
final class ReadAloud: ObservableObject {
    @Published private(set) var speech = Speech.off
    let failures = PassthroughSubject<Void, Never>()
    var speed: Float = 1 { didSet { narrator.speed = speed } }
    var onPlace: (Place) -> Void = { _ in }
    private let narrator: Narrator

    init(view: ShelfmarkReader.PagesView) {
        narrator = Narrator(view: view)
        narrator.onChange = { [weak self] part, plays in self?.speech = plays ? .playing : part == nil ? .off : .paused }
        narrator.onError = { [weak self] _ in
            self?.failures.send()
            self?.stop()
        }
    }

    func play() { narrator.play() }
    func pause() { narrator.pause() }
    func next() { narrator.next() }
    func previous() { narrator.previous() }
    func stop() { narrator.stop() }
    func close() { narrator.close() }
}

@MainActor
final class VoiceControls: ObservableObject {
    private var voice: ReadAloud?
    private var facts: [String: Any] = [:]
    private var targets: [(command: MPRemoteCommand, target: Any)] = []
    private var events: Set<AnyCancellable> = []

    func follow(_ voice: ReadAloud, of book: Book, in model: Model, _ reading: Reading, onRest: @escaping () -> Void) {
        guard self.voice == nil else { return }
        self.voice = voice
        let entry = model.catalog.find(id: book.id)
        facts = [
            MPMediaItemPropertyTitle: book.title,
            MPMediaItemPropertyArtist: entry?.byline ?? "",
            MPNowPlayingInfoPropertyMediaType: MPNowPlayingInfoMediaType.audio.rawValue,
        ]
        voice.speed = model.catalog.voiceSpeed.value.floatValue
        voice.onPlace = { if UIApplication.shared.isAway { reading.reached(next: $0) } }
        voice.$speech.dropFirst().removeDuplicates().sink { [weak self] speech in
            if speech == .playing {
                model.catalog.player.close()
                reading.resume()
            } else if UIApplication.shared.isAway {
                reading.pause()
                onRest()
            }
            self?.show(speech)
        }
        .store(in: &events)
        Task {
            guard let entry, let cover = await model.cover(entry, width: 800) else { return }
            facts[MPMediaItemPropertyArtwork] = picture(cover)
            show(voice.speech)
        }
    }

    func close() {
        voice?.close()
        voice = nil
        events = []
        show(.off)
    }

    private func show(_ speech: Speech) {
        guard speech != .off else {
            guard !targets.isEmpty else { return }
            targets.forEach { $0.command.removeTarget($0.target) }
            targets = []
            skips(true)
            MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
            return
        }
        takeCommands()
        facts[MPNowPlayingInfoPropertyPlaybackRate] = speech == .playing ? 1.0 : 0.0
        MPNowPlayingInfoCenter.default().nowPlayingInfo = facts
    }

    private func takeCommands() {
        guard targets.isEmpty else { return }
        let center = MPRemoteCommandCenter.shared()
        skips(false)
        take(center.playCommand) { $0.play() }
        take(center.pauseCommand) { $0.pause() }
        take(center.togglePlayPauseCommand) { $0.speech == .playing ? $0.pause() : $0.play() }
        take(center.nextTrackCommand) { $0.next() }
        take(center.previousTrackCommand) { $0.previous() }
    }

    private func take(_ command: MPRemoteCommand, _ act: @escaping (ReadAloud) -> Void) {
        let target = command.addTarget { [weak self] _ in
            guard let voice = self?.voice else { return .noActionableNowPlayingItem }
            act(voice)
            return .success
        }
        targets.append((command, target))
    }

    private func skips(_ on: Bool) {
        let center = MPRemoteCommandCenter.shared()
        [center.skipBackwardCommand, center.skipForwardCommand, center.changePlaybackPositionCommand].forEach { $0.isEnabled = on }
    }
}

struct VoiceBar: View {
    let model: Model
    @ObservedObject var voice: ReadAloud
    @State private var speed: Float

    init(model: Model, voice: ReadAloud) {
        self.model = model
        self.voice = voice
        _speed = State(initialValue: model.catalog.voiceSpeed.value.floatValue)
    }

    var body: some View {
        if voice.speech == .off {
            Button("Read aloud", systemImage: "speaker.wave.2") {
                model.catalog.player.close()
                voice.play()
            }
            .fontWeight(.semibold)
            .padding(.top, 8)
        } else {
            HStack {
                SpeedMenu(speeds: model.catalog.voiceSpeeds, speed: speed) {
                    speed = $0
                    model.catalog.setVoiceSpeed(speed: $0)
                    voice.speed = $0
                }
                Spacer()
                button("Previous sentence", "backward.end.fill") { voice.previous() }
                Spacer()
                if voice.speech == .playing {
                    button("Pause", "pause.fill") { voice.pause() }
                } else {
                    button("Play", "play.fill") { voice.play() }
                }
                Spacer()
                button("Next sentence", "forward.end.fill") { voice.next() }
                Spacer()
                button("Stop reading aloud", "stop.fill") { voice.stop() }
            }
            .font(.title3)
            .labelStyle(.iconOnly)
        }
    }

    private func button(_ title: String, _ image: String, act: @escaping () -> Void) -> some View {
        Button(title, systemImage: image, action: act).frame(minWidth: 44, minHeight: 44)
    }
}

private extension UIApplication {
    var isAway: Bool { connectedScenes.allSatisfy { !($0 is UIWindowScene) || $0.activationState == .background } }
}
