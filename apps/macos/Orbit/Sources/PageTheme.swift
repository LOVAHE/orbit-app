import AppKit

enum PageTheme: String {
    case light
    case dark

    @MainActor
    static var system: PageTheme {
        NSApp.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? .dark : .light
    }

    var background: NSColor {
        switch self {
        case .light:
            return NSColor(srgbRed: 244 / 255, green: 245 / 255, blue: 246 / 255, alpha: 1)
        case .dark:
            return NSColor(srgbRed: 14 / 255, green: 15 / 255, blue: 17 / 255, alpha: 1)
        }
    }
}
