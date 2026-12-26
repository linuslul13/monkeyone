//! German on German systems, English everywhere else.

use std::sync::OnceLock;

/// Same order as gettext: the first variable that is set decides.
fn is_german(var: impl Fn(&str) -> Option<String>) -> bool {
    let set = |name: &str| var(name).filter(|v| !v.is_empty());
    let locale = set("LC_ALL").or_else(|| set("LC_MESSAGES")).or_else(|| set("LANG")).unwrap_or_default();
    if locale.is_empty() || locale == "C" || locale.starts_with("C.") || locale == "POSIX" {
        return false;
    }
    set("LANGUAGE").unwrap_or(locale).split(':').next().is_some_and(|l| l == "de" || l.starts_with("de_"))
}

pub fn german() -> bool {
    static GERMAN: OnceLock<bool> = OnceLock::new();
    *GERMAN.get_or_init(|| is_german(|name| std::env::var(name).ok()))
}

/// Text in the language of the user.
pub fn tr(de: &'static str, en: &'static str) -> &'static str {
    if german() { de } else { en }
}

/// `format!` in the language of the user: `trf!("{n} Profile", "{n} profiles")`,
/// with arguments `trf!("Peer {}: fehlt", "Peer {}: missing"; i)`.
#[macro_export]
macro_rules! trf {
    ($de:literal, $en:literal $(; $($arg:expr),+)?) => {
        if $crate::lang::german() { format!($de $(, $($arg),+)?) } else { format!($en $(, $($arg),+)?) }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_locale() {
        let german = |vars: &[(&str, &str)]| {
            is_german(|name| vars.iter().find(|(n, _)| *n == name).map(|(_, v)| v.to_string()))
        };
        assert!(german(&[("LANG", "de_DE.UTF-8")]));
        assert!(german(&[("LANG", "de_AT.UTF-8"), ("LC_ALL", "")]));
        assert!(german(&[("LANG", "en_US.UTF-8"), ("LANGUAGE", "de:en")]));
        assert!(!german(&[]));
        assert!(!german(&[("LANG", "en_US.UTF-8")]));
        assert!(!german(&[("LANG", "de_DE.UTF-8"), ("LC_ALL", "C")]));
        assert!(!german(&[("LANG", "de_DE.UTF-8"), ("LC_MESSAGES", "en_GB.UTF-8")]));
        assert!(!german(&[("LANG", "den_CA.UTF-8")]));
    }
}
