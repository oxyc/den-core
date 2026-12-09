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

#[cfg(test)]
mod tests {
    use super::canonical;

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
