import AppKit
import WebKit

final class OrbitWebView: WKWebView {
    var onBack: (() -> Void)?

    private static let hiddenMenuItems: Set<String> = [
        "WKMenuItemIdentifierAddHighlightToCurrentQuickNote",
        "WKMenuItemIdentifierAddHighlightToNewQuickNote",
        "WKMenuItemIdentifierCopyLinkWithHighlight",
        "WKMenuItemIdentifierDownloadImage",
        "WKMenuItemIdentifierDownloadLinkedFile",
        "WKMenuItemIdentifierDownloadMedia",
        "WKMenuItemIdentifierGoBack",
        "WKMenuItemIdentifierGoForward",
        "WKMenuItemIdentifierOpenFrameInNewWindow",
        "WKMenuItemIdentifierOpenImageInNewWindow",
        "WKMenuItemIdentifierOpenLink",
        "WKMenuItemIdentifierOpenLinkInNewWindow",
        "WKMenuItemIdentifierOpenMediaInNewWindow",
        "WKMenuItemIdentifierReload",
        "WKMenuItemIdentifierRevealImage",
        "WKMenuItemIdentifierSearchWeb",
        "WKMenuItemIdentifierShareMenu",
    ]

    private let swipeDistance: CGFloat = 120
    private var swipeX: CGFloat = 0
    private var swipeY: CGFloat = 0
    private var swiping = false

    override func willOpenMenu(_ menu: NSMenu, with event: NSEvent) {
        for item in menu.items where Self.hiddenMenuItems.contains(item.identifier?.rawValue ?? "") {
            menu.removeItem(item)
        }
        var previousWasSeparator = true
        for item in menu.items {
            if item.isSeparatorItem && previousWasSeparator {
                menu.removeItem(item)
            } else {
                previousWasSeparator = item.isSeparatorItem
            }
        }
        if let last = menu.items.last, last.isSeparatorItem {
            menu.removeItem(last)
        }
        super.willOpenMenu(menu, with: event)
    }

    override func scrollWheel(with event: NSEvent) {
        super.scrollWheel(with: event)
        guard NSEvent.isSwipeTrackingFromScrollEventsEnabled, event.momentumPhase.isEmpty else {
            return
        }
        let towardRight = event.isDirectionInvertedFromDevice ? event.scrollingDeltaX : -event.scrollingDeltaX
        if event.phase.contains(.began) {
            swiping = true
            swipeX = 0
            swipeY = 0
        }
        guard swiping else {
            return
        }
        if event.phase.contains(.changed) || event.phase.contains(.began) {
            swipeX += towardRight
            swipeY += abs(event.scrollingDeltaY)
        }
        if event.phase.contains(.ended) {
            swiping = false
            if swipeX > swipeDistance && swipeX > swipeY * 3 {
                onBack?()
            }
        } else if event.phase.contains(.cancelled) {
            swiping = false
        }
    }
}
