use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};

static LANG: AtomicU8 = AtomicU8::new(0);

/// Sprache für Protokoll und Konsole (die Oberfläche setzt sie beim Umschalten).
pub fn set_lang(l: Lang) {
    LANG.store(if l == Lang::En { 1 } else { 0 }, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    if LANG.load(Ordering::Relaxed) == 1 { Lang::En } else { Lang::De }
}

/// `tr!("deutsch {}", "english {}", arg)` wählt je nach eingestellter Sprache.
#[macro_export]
macro_rules! tr {
    ($de:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::config::lang() == $crate::config::Lang::En { format!($en $(, $a)*) } else { format!($de $(, $a)*) }
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    De,
    En,
}

impl Lang {
    pub fn parse(s: &str) -> Lang {
        if s.eq_ignore_ascii_case("en") {
            Lang::En
        } else {
            Lang::De
        }
    }
}

/// Zielordner innerhalb des sortierten Ordners.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bucket {
    Duplicates,
    Similar,
    Errors,
}

pub const ALL_BUCKETS: [Bucket; 3] = [Bucket::Duplicates, Bucket::Similar, Bucket::Errors];

impl Bucket {
    pub fn dir(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Bucket::Duplicates, Lang::De) => "_duplikate_2_delete",
            (Bucket::Duplicates, Lang::En) => "_duplicates_2_delete",
            (Bucket::Similar, Lang::De) => "aehnlich_zum_pruefen",
            (Bucket::Similar, Lang::En) => "similar_to_review",
            (Bucket::Errors, Lang::De) => "fehler",
            (Bucket::Errors, Lang::En) => "errors",
        }
    }
}

/// Ordnername im Zielordner, der beim Einlesen übersprungen wird.
pub const STATE_DIR: &str = ".tidyframe";

pub fn is_managed_dir(name: &str) -> bool {
    name == STATE_DIR
        || ALL_BUCKETS
            .iter()
            .any(|b| b.dir(Lang::De) == name || b.dir(Lang::En) == name)
}

#[derive(Clone, Debug)]
pub struct Config {
    pub root: PathBuf,
    pub dry_run: bool,
    pub lang: Lang,
    /// Maximaler Hamming-Abstand (0..=64) für "ähnlich".
    pub similar_threshold: u32,
}

impl Config {
    pub fn new(root: PathBuf) -> Self {
        Config {
            root,
            dry_run: true,
            lang: Lang::De,
            similar_threshold: 6,
        }
    }
}
