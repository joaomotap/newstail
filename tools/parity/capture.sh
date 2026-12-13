#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
if [[ ${1:-} == --check ]]; then exec python3 tools/parity/check.py; fi
: "${SWIFT_REFERENCE:?Set SWIFT_REFERENCE to the absolute Mac News Ticker package path}"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp -R "$SWIFT_REFERENCE"/{Sources,Tests,Package.swift} "$tmp/"
cli="$tmp/Sources/NewsTickerCLI"
cp tools/parity/Fixture.swift "$cli/"
sed -i '' 's/TickerSession()/TickerSession(loadSettings: Fixture.settings, fetcher: Fixture())/' "$cli/NewsTickerCommand.swift"
sed -i '' 's/lastRefresh = Date()/lastRefresh = Date(timeIntervalSince1970: 1797087600)/' "$cli/TickerSession.swift"
# Foundation otherwise applies the host user's date and 24-hour overrides.
sed -i '' 's/formatted(date: .omitted, time: .shortened)/formatted(.dateTime.hour().minute().locale(Locale(identifier: "en_US")))/;s/day(.twoDigits).hour().minute())/day(.twoDigits).hour().minute().locale(Locale(identifier: "en_US")))/' "$cli/TickerSession.swift"
export CLANG_MODULE_CACHE_PATH="$tmp/cache" TZ=UTC LC_ALL=en_US.UTF-8
swift test --disable-sandbox --package-path "$tmp"
for run in 1 2; do
    python3 tools/parity/capture.py "$tmp/.build/debug/news-ticker" > "$tmp/$run.json"
done
cmp "$tmp/1.json" "$tmp/2.json"
cp "$tmp/1.json" tests/reference/manifest.json
python3 tools/parity/check.py
