use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};

static LANG: AtomicU8 = AtomicU8::new(1);

/// Language for log and console (the GUI sets it when switching).
pub fn set_lang(l: Lang) {
    LANG.store(if l == Lang::En { 1 } else { 0 }, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    if LANG.load(Ordering::Relaxed) == 1 { Lang::En } else { Lang::De }
}

/// `tr!("deutsch {}", "english {}", arg)` picks according to the configured language.
#[macro_export]
macro_rules! tr {
    ($de:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::config::lang() == $crate::config::Lang::En { format!($en $(, $a)*) } else { format!($de $(, $a)*) }
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Lang {
    De,
    #[default]
    En,
}

impl Lang {
    pub fn parse(s: &str) -> Lang {
        if s.eq_ignore_ascii_case("de") {
            Lang::De
        } else {
            Lang::En
        }
    }
}

/// Target folder inside the sorted folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bucket {
    Duplicates,
    Similar,
    Errors,
    /// Automatically found content groups (stage 5, only on request): `subjects/<group>`
    /// (German: `motive/<gruppe>`); the group's folder name is in `PlannedMove::group`.
    Subjects,
    /// Culling: technically unusable photos, `rejected/<reason>` (German: `aussortiert/<grund>`).
    Rejected,
    /// Culling after the review: the photos the user kept, `selected` (German: `verwendet`).
    Selected,
}

pub const ALL_BUCKETS: [Bucket; 6] = [Bucket::Duplicates, Bucket::Similar, Bucket::Errors, Bucket::Rejected, Bucket::Selected, Bucket::Subjects];


impl Bucket {
    pub fn dir(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Bucket::Duplicates, Lang::De) => "_duplikate_2_delete",
            (Bucket::Duplicates, Lang::En) => "_duplicates_2_delete",
            (Bucket::Similar, Lang::De) => "aehnlich_zum_pruefen",
            (Bucket::Similar, Lang::En) => "similar_to_review",
            (Bucket::Errors, Lang::De) => "fehler",
            (Bucket::Errors, Lang::En) => "errors",
            (Bucket::Subjects, Lang::De) => "motive",
            (Bucket::Subjects, Lang::En) => "subjects",
            (Bucket::Rejected, Lang::De) => "aussortiert",
            (Bucket::Rejected, Lang::En) => "rejected",
            (Bucket::Selected, Lang::De) => "verwendet",
            (Bucket::Selected, Lang::En) => "selected",
        }
    }
    /// Target folder relative to the sorted folder, with the system's path separator.
    pub fn rel(self, lang: Lang) -> PathBuf {
        self.dir(lang).split('/').collect()
    }
    pub fn is_subject(self) -> bool {
        self == Bucket::Subjects
    }
}

/// Folder name in the target folder that is skipped when scanning.
pub const STATE_DIR: &str = ".tidyframe";

pub fn is_managed_dir(name: &str) -> bool {
    name == STATE_DIR
        || ALL_BUCKETS.iter().any(|b| {
            [Lang::De, Lang::En].iter().any(|&l| b.dir(l).split('/').next() == Some(name))
        })
}

#[derive(Clone, Debug)]
pub struct Config {
    pub root: PathBuf,
    pub dry_run: bool,
    pub lang: Lang,
    /// Maximum Hamming distance (0..=64) for "similar".
    pub similar_threshold: u32,
    /// Stage 5: find content groups and plan them into `subjects/<group>` (only on request).
    pub by_class: bool,
    /// Thoroughness of the content look (1 fast … 3 thorough): how many views of each image the
    /// model sees (centre crop; plus the whole image; plus crops along the long side).
    pub detail: u8,
    /// Groups the user accepted (folder name, files). When set, stage 5 does not search again
    /// but moves exactly these files (only those that would otherwise stay).
    pub groups: Option<Vec<(String, Vec<PathBuf>)>>,
    /// Culling: sort out technically unusable photos into `_unusable/<reason>`.
    pub cull: bool,
    pub cull_settings: crate::quality::CullSettings,
    /// The user's decisions from the review view (path → true = unusable, false = keep). They
    /// override the measured verdict.
    pub cull_overrides: std::collections::HashMap<PathBuf, bool>,
    /// Culling: also move the photos that are kept, into `selected` / `verwendet`.
    pub cull_move_kept: bool,
    /// Find similar images (perceptual hash). Off: only exact copies and broken files.
    pub similar: bool,
}

impl Config {
    pub fn new(root: PathBuf) -> Self {
        Config {
            root,
            dry_run: true,
            lang: Lang::En,
            similar_threshold: 6,
            by_class: false,
            detail: 2,
            groups: None,
            cull: false,
            cull_settings: Default::default(),
            cull_overrides: Default::default(),
            cull_move_kept: false,
            similar: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subject_dirs_are_managed() {
        assert!(is_managed_dir("motive"));
        assert!(is_managed_dir("subjects"));
        assert!(is_managed_dir("fehler"));
        assert!(!is_managed_dir("personen"));
        assert!(is_managed_dir("aussortiert") && is_managed_dir("verwendet") && is_managed_dir("rejected"));
        // LightCraft's own folder is not ours.
        assert!(!is_managed_dir("_aussortiert"));
        assert_eq!(Bucket::Subjects.rel(Lang::De), PathBuf::from("motive"));
        assert!(Bucket::Subjects.is_subject() && !Bucket::Errors.is_subject());
    }
}
