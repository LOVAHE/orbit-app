import UIKit

enum Theme: String {
    case light
    case dark

    init(_ style: UIUserInterfaceStyle) {
        self = style == .dark ? .dark : .light
    }

    var background: UIColor {
        switch self {
        case .light:
            return UIColor(red: 0xF4 / 255, green: 0xF5 / 255, blue: 0xF6 / 255, alpha: 1)
        case .dark:
            return UIColor(red: 0x0E / 255, green: 0x0F / 255, blue: 0x11 / 255, alpha: 1)
        }
    }

    var statusBarStyle: UIStatusBarStyle {
        switch self {
        case .light: return .darkContent
        case .dark: return .lightContent
        }
    }
}
