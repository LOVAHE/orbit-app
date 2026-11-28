import AppKit

enum Haptics {
    static func perform(_ kind: String) {
        let pattern: NSHapticFeedbackManager.FeedbackPattern
        switch kind {
        case "ok":
            pattern = .levelChange
        case "warn":
            pattern = .generic
        default:
            pattern = .alignment
        }
        NSHapticFeedbackManager.defaultPerformer.perform(pattern, performanceTime: .now)
    }
}
