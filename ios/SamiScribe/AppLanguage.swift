import Foundation

/// The language of the controls and speaker labels. Never applied to speech or filenames.
enum AppLanguage: String, CaseIterable {
    case english = "en"
    case northernSami = "se"
    case bokmal = "nb"
    case nynorsk = "nn"

    static let preferenceKey = "interfaceLanguage"

    var name: String {
        switch self {
        case .english: return "English"
        case .northernSami: return "Davvisámegiella"
        case .bokmal: return "Norsk bokmål"
        case .nynorsk: return "Norsk nynorsk"
        }
    }

    // Select the resource bundle explicitly. Bundle.main by itself would use the
    // device's preferred language, including before the user makes a choice.
    private static let bundles = Dictionary(uniqueKeysWithValues: allCases.map { language in
        let url = Bundle.main.url(forResource: language.rawValue, withExtension: "lproj")
        return (language, url.flatMap(Bundle.init(url:)))
    }).compactMapValues { $0 }

    subscript(key: String) -> String {
        let bundle = Self.bundles[self] ?? Self.bundles[.english] ?? .main
        return bundle.localizedString(forKey: key, value: nil, table: nil)
    }

    func speaker(_ number: Int) -> String {
        "\(self["speaker"]) \(number)"
    }
}
