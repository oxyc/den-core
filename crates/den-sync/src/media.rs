//! Genuine media facts shared by client playback decisions and Hearth's source policy.

const COMMON: [(&str, &str); 24] = [
    ("en", "english"),
    ("es", "spanish"),
    ("fr", "french"),
    ("de", "german"),
    ("it", "italian"),
    ("pt", "portuguese"),
    ("ru", "russian"),
    ("ja", "japanese"),
    ("ko", "korean"),
    ("zh", "chinese"),
    ("hi", "hindi"),
    ("ta", "tamil"),
    ("te", "telugu"),
    ("ml", "malayalam"),
    ("ar", "arabic"),
    ("tr", "turkish"),
    ("th", "thai"),
    ("sv", "swedish"),
    ("da", "danish"),
    ("nb", "norwegian"),
    ("fi", "finnish"),
    ("nl", "dutch"),
    ("pl", "polish"),
    ("id", "indonesian"),
];

/// A canonical two-letter key for a language, across ISO 639-1 and both 639-2 forms.
pub fn canonical(code: &str) -> String {
    let lowered = code.to_lowercase();
    let base: String = lowered.chars().take_while(|c| c.is_alphabetic()).collect();
    if COMMON.iter().any(|(two, _)| *two == base) {
        return base;
    }
    let alias = match base.as_str() {
        "pob" | "pb" => Some("pt"),
        "scc" => Some("sr"),
        "scr" => Some("hr"),
        "eng" => Some("en"),
        "spa" => Some("es"),
        "fra" | "fre" => Some("fr"),
        "deu" | "ger" => Some("de"),
        "ita" => Some("it"),
        "por" => Some("pt"),
        "rus" => Some("ru"),
        "jpn" => Some("ja"),
        "kor" => Some("ko"),
        "zho" | "chi" => Some("zh"),
        "hin" => Some("hi"),
        "tam" => Some("ta"),
        "tel" => Some("te"),
        "mal" => Some("ml"),
        "ara" => Some("ar"),
        "tur" => Some("tr"),
        "tha" => Some("th"),
        "swe" => Some("sv"),
        "dan" => Some("da"),
        "nor" | "nob" | "no" | "nno" | "nn" => Some("nb"),
        "fin" => Some("fi"),
        "nld" | "dut" => Some("nl"),
        "pol" => Some("pl"),
        "ind" => Some("id"),
        "ice" | "isl" => Some("is"),
        "cze" | "ces" => Some("cs"),
        "slo" | "slk" => Some("sk"),
        "hun" => Some("hu"),
        "rum" | "ron" => Some("ro"),
        "bul" => Some("bg"),
        "hrv" => Some("hr"),
        "srp" => Some("sr"),
        "slv" => Some("sl"),
        "gre" | "ell" => Some("el"),
        "ukr" => Some("uk"),
        "est" => Some("et"),
        "lav" => Some("lv"),
        "lit" => Some("lt"),
        "heb" => Some("he"),
        "per" | "fas" => Some("fa"),
        "vie" => Some("vi"),
        "may" | "msa" => Some("ms"),
        _ => None,
    };
    if let Some(alias) = alias {
        return alias.into();
    }
    if let Some((two, _)) = COMMON.iter().find(|(_, name)| *name == lowered) {
        return (*two).into();
    }
    base
}

/// Release-name words that name a language. Full names come from `COMMON`; these are the scene tags and the
/// ISO 639-2 codes releases write. Three-letter codes that are also everyday words or names ("dan", "fin", "nor",
/// "may", "per", "est") are left out: a title is more likely to hold the word than the tag.
const RELEASE_TAGS: [(&str, &[&str]); 31] = [
    ("eng", &["en"]),
    ("ita", &["it"]),
    ("ger", &["de"]),
    ("deu", &["de"]),
    ("fre", &["fr"]),
    ("fra", &["fr"]),
    ("vostfr", &["fr"]),
    ("vff", &["fr"]),
    ("vfq", &["fr"]),
    ("truefrench", &["fr"]),
    ("subfrench", &["fr"]),
    ("spa", &["es"]),
    ("esp", &["es"]),
    ("castellano", &["es"]),
    ("latino", &["es"]),
    ("swe", &["sv"]),
    ("rus", &["ru"]),
    ("jpn", &["ja"]),
    ("kor", &["ko"]),
    ("chi", &["zh"]),
    ("pol", &["pl"]),
    ("por", &["pt"]),
    ("dublado", &["pt"]),
    ("tur", &["tr"]),
    ("hun", &["hu"]),
    ("cze", &["cs"]),
    ("heb", &["he"]),
    ("dut", &["nl"]),
    ("flemish", &["nl"]),
    ("ukr", &["uk"]),
    ("nordic", &["sv", "da", "nb", "fi"]),
];

/// The languages a release's file name names, canonical and in order of appearance: a language's English name
/// ("German"), a scene tag ("NORDiC", "VOSTFR") or an ISO 639-2 code ("ITA"), each as a whole word between the
/// name's separators.
pub fn filename_languages(name: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for word in name.split(|c: char| !c.is_alphanumeric()) {
        let word = word.to_lowercase();
        let codes: Vec<&str> = match RELEASE_TAGS.iter().find(|(tag, _)| *tag == word) {
            Some((_, codes)) => codes.to_vec(),
            None => COMMON
                .iter()
                .filter(|(_, language)| *language == word)
                .map(|(code, _)| *code)
                .collect(),
        };
        for code in codes {
            if !found.iter().any(|f| f == code) {
                found.push(code.to_string());
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::{canonical, filename_languages};

    #[test]
    fn release_names_name_their_languages() {
        let none: Vec<String> = Vec::new();
        assert_eq!(
            filename_languages(
                "Brothers.S01E08.On.the.Road.Again.Again.2160p.Apple.TV+.WEB-DL.DDP.5.1.Atmos.DV.H.265-BlackTV.mkv"
            ),
            none
        );
        assert_eq!(
            filename_languages("Dark.S01E01.GERMAN.1080p.WEB.x264.mkv"),
            ["de"]
        );
        assert_eq!(
            filename_languages("Movie.2020.iTA.ENG.1080p.mkv"),
            ["it", "en"]
        );
        assert_eq!(
            filename_languages("Movie 2020 NORDiC 1080p"),
            ["sv", "da", "nb", "fi"]
        );
        assert_eq!(filename_languages("Movie.2020.VOSTFR.mkv"), ["fr"]);
        // Words that are tags only by coincidence stay words.
        assert_eq!(filename_languages("Dan.in.Real.Life.2007.Fin.mkv"), none);
    }

    #[test]
    fn languages_match_across_code_forms() {
        for code in ["sv", "swe", "SV", "Swedish", "sv-SE"] {
            assert_eq!(canonical(code), "sv", "{code}");
        }
        assert_eq!(canonical("pob"), "pt");
        assert_eq!(canonical("no"), "nb");
        assert_eq!(canonical("nn-NO"), "nb");
        assert_eq!(canonical("hrv"), "hr");
        assert_eq!(canonical("ces"), canonical("cze"));
        // A code with no two-letter form here stands as itself.
        assert_eq!(canonical("fil"), "fil");
    }
}
