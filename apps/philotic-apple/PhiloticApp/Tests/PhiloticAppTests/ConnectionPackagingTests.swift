import Foundation
import XCTest

#if os(iOS)
final class ConnectionPackagingTests: XCTestCase {
    func testInstalledAppLimitsHTTPExceptionToPrivateHotel() throws {
        // Inspect the host app, not the test bundle or the project source:
        // the previous build setting silently omitted ATS from Info.plist.
        let ats = try XCTUnwrap(
            Bundle.main.object(forInfoDictionaryKey: "NSAppTransportSecurity") as? [String: Any])
        XCTAssertNil(ats["NSAllowsArbitraryLoads"])
        XCTAssertNil(ats["NSAllowsLocalNetworking"])
        let domains = try XCTUnwrap(ats["NSExceptionDomains"] as? [String: [String: Any]])
        XCTAssertEqual(Set(domains.keys), ["100.64.212.8"])
        XCTAssertEqual(domains["100.64.212.8"]?["NSExceptionAllowsInsecureHTTPLoads"] as? Bool, true)
        XCTAssertNil(domains["100.64.212.8"]?["NSIncludesSubdomains"])
        XCTAssertNotNil(Bundle.main.object(forInfoDictionaryKey: "NSLocalNetworkUsageDescription"))
    }

    func testInstalledAppDeclaresFaceIDUseForBuildApprovals() {
        // Signing with the approver key prompts for Face ID; without this
        // key in the built app's Info.plist iOS terminates the app.
        let reason = Bundle.main.object(forInfoDictionaryKey: "NSFaceIDUsageDescription") as? String
        XCTAssertFalse(reason?.isEmpty ?? true)
    }

    func testInstalledAppDeclaresOnlyExemptEncryption() {
        // Without this key App Store Connect holds every build at
        // "Missing Compliance" until someone answers by hand.
        XCTAssertEqual(Bundle.main.object(forInfoDictionaryKey: "ITSAppUsesNonExemptEncryption") as? Bool, false)
    }
}
#endif
