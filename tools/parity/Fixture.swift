import Foundation
import NewsTickerCore

struct Fixture: FeedFetching {
    static func settings() -> TickerSettings {
        var settings = TickerSettings.defaults
        settings.highlightKeywords = ["Rust"]
        settings.feedSources = ["Daily", "Weekly"].map {
            FeedSource(name: $0, urlString: "https://example.test/\($0)")
        }
        return settings
    }

    func fetch(source: FeedSource) async throws -> ParsedFeed {
        switch ProcessInfo.processInfo.environment["CASE"] {
        case "failure": throw FeedFetchError.badStatusCode(503)
        case "empty": return ParsedFeed(title: source.name, items: [])
        default:
            let file = source.name == "Daily" ? "rss.xml" : "atom.xml"
            let data = try Data(contentsOf: URL(fileURLWithPath: "tests/fixtures/" + file))
            return try FeedParser().parse(data: data, source: source)
        }
    }
}
