import AVFoundation

private let seam = 0.25
private let pace = 0.4

@MainActor
public final class Narrator: NSObject {
    public var speed: Float = 1 {
        didSet {
            if speed != oldValue { applySpeed() }
        }
    }

    public var skip = Skip()
    public var color: UInt32 = 0xFFE066
    public var onChange: (Part?, Bool) -> Void = { _, _ in }
    public var onError: (Error) -> Void = { _ in }

    public private(set) var part: Part?
    public private(set) var isPlaying = false

    private let view: PagesView
    private let folder = FileManager.default.temporaryDirectory.appendingPathComponent("sounds")
    private let voice = AVSpeechSynthesizer()

    private var turn = 0
    private var alone = false
    private var speaks = false
    private var interrupted = false
    private var following: Result<Part?, Error>?
    private var ended = false
    private var followed = Date.distantPast
    private var watch: Timer?

    private var player: AVAudioPlayer?
    private var source: String?
    private var utterance: AVSpeechUtterance?
    private var spokenFrom = 0
    private var spokenTo = 0

    public init(view: PagesView) {
        self.view = view
        super.init()
        try? FileManager.default.removeItem(at: folder)
        view.narrator = self
        voice.delegate = self
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(interruption), name: AVAudioSession.interruptionNotification, object: nil)
        center.addObserver(self, selector: #selector(unplugged), name: AVAudioSession.routeChangeNotification, object: nil)
    }

    public func play() {
        guard !isPlaying else { return }
        guard let part else { return start() }
        if alone { return say(part, alone: true, resumes: true) }
        view.shows(part) { isShown in
            if isShown { self.say(part, resumes: true) } else { self.start() }
        }
    }

    public func pause() {
        interrupted = false
        guard isPlaying else { return }
        rest()
        onChange(part, false)
    }

    public func stop() {
        pause()
        turn += 1
        part = nil
        view.speak(nil, color: color)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        onChange(nil, false)
    }

    public func next() {
        jump { [skip] in try $0.partAfter(part: $1, skip: skip) }
    }

    public func previous() {
        jump { [skip] in try $0.partBefore(part: $1, skip: skip) }
    }

    public func leave() {
        jump { [skip] in try $0.partOutside(part: $1, skip: skip) }
    }

    public func close() {
        stop()
        player = nil
        source = nil
        try? FileManager.default.removeItem(at: folder)
    }

    func toggle(_ sound: Part) {
        let isSame = alone && part?.range == sound.range
        if isSame, isPlaying { pause() } else { say(sound, alone: true, resumes: isSame) }
    }

    func moved() {
        guard isPlaying, !alone, let part else { return }
        view.shows(part) { isShown in
            if !isShown, self.isPlaying { self.start() }
        }
    }

    private func start() {
        view.firstPart(skip) { part in
            if let part { self.say(part) } else { self.stop() }
        }
    }

    private func jump(to place: @escaping (EpubReader, Part) throws -> Part?) {
        guard let part else { return }
        view.query({ try place($0, part) }, then: { found in
            if let found = found ?? nil { self.say(found) }
        })
    }

    private func say(_ part: Part, alone: Bool = false, resumes: Bool = false) {
        if !isPlaying {
            let session = AVAudioSession.sharedInstance()
            try? session.setCategory(.playback, mode: .spokenAudio)
            try? session.setActive(true)
        }
        turn += 1
        isPlaying = true
        interrupted = false
        ended = false
        self.part = part
        self.alone = alone
        speaks = false
        watch?.invalidate()
        view.speak(part, color: color)
        onChange(part, true)
        prepareNext(after: part)
        guard let clip = part.clip else { return speak(part, resumes: resumes) }
        hush()
        let (current, source, folder) = (turn, source, folder.path)
        view.query({ book in
            let path = try book.saveSound(path: clip.path, folder: folder, caf: true)
            if path == source { return (path, nil) }
            let player = try AVAudioPlayer(contentsOf: URL(fileURLWithPath: path))
            player.enableRate = true
            player.prepareToPlay()
            return (path, player)
        }, then: { (found: (String, AVAudioPlayer?)?) in
            guard current == self.turn else { return }
            if let (path, player) = found {
                self.play(clip, path, player, resumes: resumes)
            } else if part.text.isEmpty {
                self.end()
            } else {
                self.speak(part, resumes: false)
            }
        })
    }

    private func prepareNext(after part: Part) {
        following = nil
        guard !alone else { return }
        let (current, skip, folder) = (turn, skip, folder.path)
        view.query({ book in
            Result {
                let next = try book.partAfter(part: part, skip: skip)
                if let clip = next?.clip { _ = try? book.saveSound(path: clip.path, folder: folder, caf: true) }
                return next
            }
        }, then: { found in
            guard current == self.turn else { return }
            self.following = found
            if self.ended { self.goOn() }
        })
    }

    private func end() {
        ended = true
        watch?.invalidate()
        let next = (try? following?.get())?.clip
        let goesOn = next != nil && next?.path == part?.clip?.path && abs((next?.start ?? 0) - (part?.clip?.end ?? -1)) < seam
        if !goesOn { player?.pause() }
        if alone { return stop() }
        if following != nil { goOn() }
    }

    private func goOn() {
        do {
            if let next = try following?.get() { say(next) } else { stop() }
        } catch {
            pause()
            onError(error)
        }
    }

    private func rest() {
        turn += 1
        isPlaying = false
        watch?.invalidate()
        player?.pause()
        hush()
    }

    private func hush() {
        utterance = nil
        voice.stopSpeaking(at: .immediate)
    }

    private func applySpeed() {
        player?.rate = speed
        if isPlaying, speaks, let part { speak(part, resumes: true) }
    }

    private func speak(_ part: Part, resumes: Bool) {
        speaks = true
        player?.pause()
        hush()
        let text = NSMutableAttributedString(string: part.text)
        for sound in part.sounds {
            let range = NSRange(location: Int(sound.start), length: Int(sound.end - sound.start))
            text.addAttribute(NSAttributedString.Key(AVSpeechSynthesisIPANotationAttribute), value: sound.ipa, range: range)
        }
        spokenFrom = resumes ? min(spokenTo, text.length) : 0
        spokenTo = spokenFrom
        let rest = NSRange(location: spokenFrom, length: text.length - spokenFrom)
        let utterance = AVSpeechUtterance(attributedString: text.attributedSubstring(from: rest))
        utterance.voice = part.language.flatMap(voice(for:))
        utterance.rate = min(AVSpeechUtteranceDefaultSpeechRate * speed, AVSpeechUtteranceMaximumSpeechRate)
        self.utterance = utterance
        voice.speak(utterance)
        tick()
    }

    private func voice(for language: String) -> AVSpeechSynthesisVoice? {
        let primary = language.prefix { $0 != "-" }.lowercased()
        let own = AVSpeechSynthesisVoice.currentLanguageCode()
        if language.lowercased() == primary, own.lowercased().hasPrefix(primary + "-") { return AVSpeechSynthesisVoice(language: own) }
        return AVSpeechSynthesisVoice(language: language)
            ?? AVSpeechSynthesisVoice.speechVoices().first { $0.language.lowercased().hasPrefix(primary + "-") }
    }

    private func play(_ clip: Clip, _ path: String, _ new: AVAudioPlayer?, resumes: Bool) {
        if let new {
            player?.stop()
            player = new
            source = path
            new.delegate = self
        }
        guard let player else { return }
        let at = player.currentTime
        let isInside = at >= clip.start && at < clip.end ?? .infinity
        let goesOn = player.isPlaying && abs(at - clip.start) < seam
        if !goesOn, !(resumes && isInside) {
            guard clip.start < player.duration else { return end() }
            player.currentTime = clip.start
        }
        player.rate = speed
        if !player.isPlaying { player.play() }
        tick()
    }

    private func tick() {
        watch?.invalidate()
        guard isPlaying, let part else { return }
        let (at, start, end): (Double, Double, Double)
        if speaks {
            (at, start, end) = (Double(spokenTo), 0, Double(part.text.utf16.count))
        } else {
            guard let player, let clip = part.clip else { return }
            (at, start, end) = (player.currentTime, clip.start, clip.end ?? player.duration)
            if clip.end != nil, at >= end { return self.end() }
        }
        if !alone, Date().timeIntervalSince(followed) > pace {
            followed = Date()
            view.follow(part, share: (at - start) / max(end - start, 0.001))
        }
        let timer = Timer(timeInterval: 0.04, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.tick() }
        }
        RunLoop.main.add(timer, forMode: .common)
        watch = timer
    }

    @objc private nonisolated func interruption(_ notification: Notification) {
        let value = { (key: String) in notification.userInfo?[key] as? UInt ?? 0 }
        let began = value(AVAudioSessionInterruptionTypeKey) == AVAudioSession.InterruptionType.began.rawValue
        let options = AVAudioSession.InterruptionOptions(rawValue: value(AVAudioSessionInterruptionOptionKey))
        DispatchQueue.main.async {
            if began, self.isPlaying {
                self.pause()
                self.interrupted = true
            } else if !began, self.interrupted, options.contains(.shouldResume) {
                self.play()
            }
        }
    }

    @objc private nonisolated func unplugged(_ notification: Notification) {
        let reason = notification.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
        guard reason == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue else { return }
        DispatchQueue.main.async { self.pause() }
    }
}

extension Narrator: AVAudioPlayerDelegate {
    public nonisolated func audioPlayerDidFinishPlaying(_ player: AVAudioPlayer, successfully _: Bool) {
        let finished = ObjectIdentifier(player)
        DispatchQueue.main.async {
            guard self.isPlaying, !self.speaks, !self.ended, self.player.map(ObjectIdentifier.init) == finished else { return }
            self.end()
        }
    }
}

extension Narrator: AVSpeechSynthesizerDelegate {
    public nonisolated func speechSynthesizer(_: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) {
        let finished = ObjectIdentifier(utterance)
        DispatchQueue.main.async {
            guard self.isPlaying, self.utterance.map(ObjectIdentifier.init) == finished else { return }
            self.end()
        }
    }

    public nonisolated func speechSynthesizer(
        _: AVSpeechSynthesizer,
        willSpeakRangeOfSpeechString range: NSRange,
        utterance: AVSpeechUtterance
    ) {
        let speaking = ObjectIdentifier(utterance)
        DispatchQueue.main.async {
            guard self.utterance.map(ObjectIdentifier.init) == speaking else { return }
            self.spokenTo = self.spokenFrom + range.location
        }
    }
}
