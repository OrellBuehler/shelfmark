import AVFoundation
import Combine
import MediaPlayer
import Shared
import UIKit

@MainActor
final class PhoneSpeaker: NSObject, ObservableObject, @preconcurrency Speaker {
    private struct Goal: Equatable {
        let track: Int32
        let offset: Int64
    }

    private struct Shown {
        let book: Int64
        let chapter: Int32?
        let plays: Bool
        let speed: Float
        let place: Double
        let at = Date()

        func leads(to next: Shown) -> Bool {
            let passed = plays ? next.at.timeIntervalSince(at) * Double(speed) : 0
            return book == next.book && chapter == next.chapter && plays == next.plays && speed == next.speed && abs(place + passed - next.place) < 1.5
        }
    }

    @Published private(set) var playing: Playing?
    @Published private(set) var problem: Problem?
    private let player: Player
    private let sounds = AVQueuePlayer()
    private var sound: Sound?
    private var artwork: MPMediaItemArtwork?
    private var parts: [AVPlayerItem: Int32] = [:]
    private var goal: Goal?
    private var lands = false
    private var wants = false
    private var routed = true
    private var stopped: Date?
    private var interrupted = false
    private var shown: Shown?
    private var events: Set<AnyCancellable> = []

    init(player: Player) {
        self.player = player
        super.init()
        player.speaker = self
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .spokenAudio, policy: .longFormAudio)
        sounds.publisher(for: \.rate).map { _ in }
            .merge(
                with: sounds.publisher(for: \.timeControlStatus).map { _ in },
                sounds.publisher(for: \.currentItem?.status).map { _ in }
            )
            .receive(on: DispatchQueue.main)
            .sink { [weak self] in self?.changed() }
            .store(in: &events)
        on(AVPlayerItem.didPlayToEndTimeNotification) { $0.finished($1.object as? AVPlayerItem) }
        on(AVPlayerItem.failedToPlayToEndTimeNotification) { speaker, _ in speaker.player.failed() }
        on(AVAudioSession.interruptionNotification) { $0.interrupt($1.userInfo ?? [:]) }
        takeCommands()
        Task { for await playing in player.playing { self.show(playing) } }
        Task { for await problem in player.problem { self.problem = problem } }
    }

    var track: Int32 { goal?.track ?? sounds.currentItem.flatMap { parts[$0] } ?? 0 }

    var offset: Int64 {
        let seconds = sounds.currentTime().seconds
        return goal?.offset ?? (seconds.isFinite ? Int64(seconds * 1000) : 0)
    }

    func load(sound: Sound, track: Int32, offset: Int64, speed: Float) {
        self.sound = sound
        artwork = sound.cover.flatMap { UIImage(contentsOfFile: $0) }.map(picture)
        sounds.defaultRate = speed
        seek(track: track, offset: offset)
    }

    func play() {
        wants = true
        interrupted = false
        #if os(watchOS)
            route()
        #else
            try? AVAudioSession.sharedInstance().setActive(true)
        #endif
        start()
        report()
    }

    private func start() {
        if wants, routed, goal == nil { sounds.play() }
    }

    func pause() {
        wants = false
        interrupted = false
        stopped = nil
        sounds.pause()
        linger()
        report()
    }

    func seek(track: Int32, offset: Int64) {
        goal = Goal(track: track, offset: offset)
        if sounds.currentItem.flatMap({ parts[$0] }) != track {
            sounds.pause()
            sounds.removeAllItems()
            parts = [:]
            lands = false
            append(track)
        }
        report()
    }

    func setSpeed(speed: Float) {
        sounds.defaultRate = speed
        if sounds.rate > 0 { sounds.rate = speed }
    }

    func stop() {
        wants = false
        sounds.pause()
        sounds.removeAllItems()
        sound = nil
        artwork = nil
        parts = [:]
        goal = nil
        lands = false
        clear()
        linger()
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    private func append(_ track: Int32) {
        guard let sound, sound.tracks.indices.contains(Int(track)) else { return }
        let source = sound.tracks[Int(track)].source
        let asset: AVURLAsset
        if source.hasPrefix("/") {
            asset = AVURLAsset(url: URL(filePath: source))
        } else if let url = URL(string: source) {
            let cookies = HTTPCookie.cookies(withResponseHeaderFields: ["Set-Cookie": "\(sound.cookie ?? ""); Path=/"], for: url)
            asset = AVURLAsset(url: url, options: [AVURLAssetHTTPCookiesKey: cookies])
        } else {
            return
        }
        let item = AVPlayerItem(asset: asset)
        parts[item] = track
        sounds.insert(item, after: nil)
    }

    private func report() {
        Task { changed() }
    }

    private func changed() {
        guard sound != nil, let item = sounds.currentItem else { return }
        if item.status == .failed { return player.failed() }
        let ready = item.status == .readyToPlay
        if ready {
            if goal != nil {
                land(item)
            } else if wants, routed, sounds.rate == 0 {
                wants = false
                stopped = Date()
            }
            fill(after: item)
        }
        player.changed(plays: wants, loads: wants && (!ready || !routed || sounds.timeControlStatus == .waitingToPlayAtSpecifiedRate))
    }

    private func land(_ item: AVPlayerItem) {
        guard let goal, !lands else { return }
        lands = true
        let time = CMTime(value: goal.offset, timescale: 1000)
        sounds.seek(to: time, toleranceBefore: .zero, toleranceAfter: .zero) { [weak self] _ in
            Task { @MainActor in self?.landed(item, goal) }
        }
    }

    private func landed(_ item: AVPlayerItem, _ reached: Goal) {
        guard item === sounds.currentItem else { return }
        lands = false
        if goal == reached {
            goal = nil
            start()
        }
        changed()
    }

    private func fill(after item: AVPlayerItem) {
        guard let sound, let track = parts[item] else { return }
        let more = Int(track) + 1 < sound.tracks.count
        sounds.actionAtItemEnd = more ? .advance : .pause
        if more, sounds.items().count == 1 { append(track + 1) }
    }

    private func finished(_ item: AVPlayerItem?) {
        guard let sound, let item, let track = parts[item], goal == nil, Int(track) == sound.tracks.count - 1 else { return }
        player.ended()
    }

    private func interrupt(_ facts: [AnyHashable: Any]) {
        let kind = (facts[AVAudioSessionInterruptionTypeKey] as? UInt).flatMap(AVAudioSession.InterruptionType.init(rawValue:))
        let options = AVAudioSession.InterruptionOptions(rawValue: facts[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0)
        if kind == .began {
            interrupted = wants || stopped.map { -$0.timeIntervalSinceNow < 2 } ?? false
        } else if interrupted {
            interrupted = false
            if options.contains(.shouldResume) { player.play() }
        }
    }

    #if os(watchOS)
        private func route() {
            routed = false
            Task {
                let found = (try? await AVAudioSession.sharedInstance().activate()) ?? false
                routed = true
                if !found { wants = false }
                start()
                changed()
            }
        }

        private func linger() {
            ProcessInfo.processInfo.performExpiringActivity(withReason: "Send the place") { expired in
                if !expired { Thread.sleep(forTimeInterval: 10) }
            }
        }
    #else
        private func linger() {
            let task = UIApplication.shared.beginBackgroundTask()
            Task {
                try? await Task.sleep(for: .seconds(10))
                UIApplication.shared.endBackgroundTask(task)
            }
        }
    #endif

    private func on(_ name: Notification.Name, _ act: @escaping (PhoneSpeaker, Notification) -> Void) {
        NotificationCenter.default.publisher(for: name)
            .receive(on: DispatchQueue.main)
            .sink { [weak self] note in
                if let self { act(self, note) }
            }
            .store(in: &events)
    }

    private func takeCommands() {
        let center = MPRemoteCommandCenter.shared()
        let back = NSNumber(value: Player.companion.BACK / 1000)
        let forward = NSNumber(value: Player.companion.FORWARD / 1000)
        center.skipBackwardCommand.preferredIntervals = [back]
        center.skipForwardCommand.preferredIntervals = [forward]
        take(center.playCommand) { player, _ in player.play() }
        take(center.pauseCommand) { player, _ in player.pause() }
        take(center.togglePlayPauseCommand) { player, _ in player.toggle() }
        take(center.skipBackwardCommand) { player, _ in player.back() }
        take(center.skipForwardCommand) { player, _ in player.forward() }
        take(center.previousTrackCommand) { player, _ in player.back() }
        take(center.nextTrackCommand) { player, _ in player.forward() }
        take(center.changePlaybackPositionCommand) { [weak self] player, event in
            guard let event = event as? MPChangePlaybackPositionCommandEvent else { return }
            player.seek(position: (self?.playing?.section?.start ?? 0) + Int64(event.positionTime * 1000))
        }
    }

    private func take(_ command: MPRemoteCommand, _ act: @escaping (Player, MPRemoteCommandEvent) -> Void) {
        command.addTarget { [weak self] event in
            guard let self, playing != nil else { return .noActionableNowPlayingItem }
            act(player, event)
            return .success
        }
    }

    private func clear() {
        if shown != nil { MPNowPlayingInfoCenter.default().nowPlayingInfo = nil }
        shown = nil
    }

    private func show(_ now: Playing?) {
        playing = now
        guard let now else { return clear() }
        let start = now.section?.start ?? 0
        let end = now.section?.end ?? now.duration
        let next = Shown(
            book: now.entry.id,
            chapter: now.section?.index,
            plays: now.plays && !now.loads,
            speed: now.speed,
            place: Double(now.position - start) / 1000
        )
        if let shown, shown.leads(to: next) { return }
        shown = next
        var facts: [String: Any] = [
            MPMediaItemPropertyTitle: now.entry.title,
            MPMediaItemPropertyArtist: now.section?.title ?? now.entry.byline,
            MPMediaItemPropertyAlbumTitle: now.entry.byline,
            MPMediaItemPropertyPlaybackDuration: Double(end - start) / 1000,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: next.place,
            MPNowPlayingInfoPropertyPlaybackRate: next.plays ? Double(now.speed) : 0,
            MPNowPlayingInfoPropertyDefaultPlaybackRate: Double(now.speed),
            MPNowPlayingInfoPropertyMediaType: MPNowPlayingInfoMediaType.audio.rawValue,
        ]
        facts[MPMediaItemPropertyArtwork] = artwork
        MPNowPlayingInfoCenter.default().nowPlayingInfo = facts
    }
}

func picture(_ image: UIImage) -> MPMediaItemArtwork {
    MPMediaItemArtwork(boundsSize: image.size) { _ in image }
}
