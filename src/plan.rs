use crate::config::Bucket;
use crate::hashing::{hamming, hamming_fine, Analysis};
use crate::log;
use crate::scan::FileEntry;
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedMove {
    pub from: PathBuf,
    pub bucket: Bucket,
    /// The original that is kept (not for errors).
    pub keep: Option<PathBuf>,
    /// Content group folder below `subjects/` (only for `Bucket::Subjects`).
    pub group: Option<String>,
}

pub struct Item<'a> {
    pub file: &'a FileEntry,
    pub analysis: &'a Analysis,
}

/// Picks the original in a group: oldest modification time, then shortest path, then path.
fn better(a: &Item, b: &Item) -> bool {
    file_better(a.file, b.file)
}

pub fn file_better(a: &FileEntry, b: &FileEntry) -> bool {
    (a.mtime, a.path.as_os_str().len(), &a.path) < (b.mtime, b.path.as_os_str().len(), &b.path)
}

/// Chooses the original among `idxs` (indices into `files`).
pub fn best_index(files: &[FileEntry], idxs: &[usize]) -> usize {
    *idxs.iter().reduce(|a, b| if file_better(&files[*b], &files[*a]) { b } else { a }).unwrap()
}

/// `fine` returns the fine hash (stage 4) for the given item indices, only for unclear pairs.
/// Computes the fine hashes for the given item indices (None = cannot decode).
pub type FineHashes<'a> = &'a dyn Fn(&[usize]) -> Vec<Option<[u64; 4]>>;

pub fn build(items: &[Item], threshold: u32, fine: FineHashes) -> Vec<PlannedMove> {
    let mut moves = Vec::new();
    let mut taken = vec![false; items.len()];

    // Broken files
    for (i, it) in items.iter().enumerate() {
        if it.analysis.broken {
            moves.push(PlannedMove { from: it.file.path.clone(), bucket: Bucket::Errors, keep: None, group: None });
            taken[i] = true;
        }
    }

    // Exact duplicates by content
    let mut groups: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, it) in items.iter().enumerate() {
        if let (false, Some(h)) = (taken[i], it.analysis.blake3.as_deref()) {
            groups.entry(h).or_default().push(i);
        }
    }
    for idxs in groups.values().filter(|g| g.len() > 1) {
        let best = *idxs.iter().reduce(|a, b| if better(&items[*b], &items[*a]) { b } else { a }).unwrap();
        for &i in idxs {
            if i != best {
                moves.push(PlannedMove {
                    from: items[i].file.path.clone(),
                    bucket: Bucket::Duplicates,
                    keep: Some(items[best].file.path.clone()),
                    group: None,
                });
                taken[i] = true;
            }
        }
    }

    // Similar images (perceptual hash), only among the remaining images
    let cand: Vec<usize> = (0..items.len()).filter(|&i| !taken[i] && items[i].analysis.dhash.is_some()).collect();
    let mut parent: Vec<usize> = (0..cand.len()).collect();
    fn find(p: &mut [usize], x: usize) -> usize {
        let mut r = x;
        while p[r] != r {
            r = p[r];
        }
        let mut c = x;
        while p[c] != r {
            let n = p[c];
            p[c] = r;
            c = n;
        }
        r
    }
    // Stage 3: coarse comparison. Decide clear cases at once, collect unclear ones for stage 4.
    let sure = threshold / 2;
    let maybe = (threshold * 2).min(64);
    let hashes: Vec<u64> = cand.iter().map(|&i| items[i].analysis.dhash.unwrap()).collect();
    let classified: Vec<(usize, usize, bool)> = (0..hashes.len())
        .into_par_iter()
        .flat_map_iter(|a| {
            let ha = hashes[a];
            let hs = &hashes;
            ((a + 1)..hs.len()).filter_map(move |b| {
                let d = hamming(ha, hs[b]);
                if d <= sure {
                    Some((a, b, true))
                } else if d <= maybe {
                    Some((a, b, false))
                } else {
                    None
                }
            })
        })
        .collect();
    let (sure_n, unsure): (Vec<_>, Vec<_>) = classified.iter().partition(|(_, _, s)| *s);
    for (a, b, _) in &sure_n {
        let (ra, rb) = (find(&mut parent, *a), find(&mut parent, *b));
        if ra != rb {
            parent[ra] = rb;
        }
    }
    // Stage 4: fine hash only for images in unclear pairs.
    let mut need: Vec<usize> = unsure.iter().flat_map(|(a, b, _)| [*a, *b]).collect();
    need.sort_unstable();
    need.dedup();
    let refined = unsure.len();
    let mut accepted = 0;
    if !need.is_empty() {
        let item_idx: Vec<usize> = need.iter().map(|&n| cand[n]).collect();
        let vals = fine(&item_idx);
        let map: HashMap<usize, [u64; 4]> = need.iter().zip(vals).filter_map(|(n, v)| v.map(|v| (*n, v))).collect();
        for (a, b, _) in &unsure {
            if let (Some(fa), Some(fb)) = (map.get(a), map.get(b)) {
                if hamming_fine(fa, fb) <= threshold * 4 {
                    let (ra, rb) = (find(&mut parent, *a), find(&mut parent, *b));
                    if ra != rb {
                        parent[ra] = rb;
                    }
                    accepted += 1;
                }
            }
        }
    }
    log::info(crate::tr!(
        "Ähnlichkeit: {} Bilder verglichen · {} Paare sofort als ähnlich erkannt · {} Paare waren unklar und wurden genauer geprüft, davon {} ähnlich",
        "Similarity: {} images compared · {} pairs recognised as similar at once · {} pairs were unclear and checked more closely, {} of them similar",
        cand.len(),
        sure_n.len(),
        refined,
        accepted
    ));
    let mut sim: HashMap<usize, Vec<usize>> = HashMap::new();
    for (a, &c) in cand.iter().enumerate() {
        let r = find(&mut parent, a);
        sim.entry(r).or_default().push(c);
    }
    for idxs in sim.values().filter(|g| g.len() > 1) {
        let best = *idxs.iter().reduce(|a, b| if better(&items[*b], &items[*a]) { b } else { a }).unwrap();
        let best_hash = items[best].analysis.dhash.unwrap();
        for &i in idxs {
            // Guard against chains (A~B, B~C, but A≁C): every member must be close to the original itself.
            if i != best && hamming(best_hash, items[i].analysis.dhash.unwrap()) <= maybe {
                moves.push(PlannedMove {
                    from: items[i].file.path.clone(),
                    bucket: Bucket::Similar,
                    keep: Some(items[best].file.path.clone()),
                    group: None,
                });
            }
        }
    }
    moves.sort_by(|a, b| a.from.cmp(&b.from));
    moves
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(name: &str, mtime: u64, hash: &str, d: Option<u64>, broken: bool) -> (FileEntry, Analysis) {
        (
            FileEntry { path: PathBuf::from(name), size: 1, mtime },
            Analysis { size: 1, mtime, blake3: Some(hash.into()), dhash: d, broken, ..Default::default() },
        )
    }

    #[test]
    fn exact_similar_broken() {
        let v = [
            mk("a.jpg", 1, "h1", Some(0), false),
            mk("a_copy.jpg", 2, "h1", Some(0), false),
            mk("b.jpg", 3, "h2", Some(0b11), false),
            mk("c.jpg", 4, "h3", Some(u64::MAX), false),
            mk("x.jpg", 5, "h4", None, true),
        ];
        let items: Vec<Item> = v.iter().map(|(f, a)| Item { file: f, analysis: a }).collect();
        let m = build(&items, 6, &|idx| vec![None; idx.len()]);
        let get = |n: &str| m.iter().find(|x| x.from == std::path::Path::new(n)).map(|x| x.bucket);
        assert_eq!(get("a_copy.jpg"), Some(Bucket::Duplicates));
        assert_eq!(get("b.jpg"), Some(Bucket::Similar));
        assert_eq!(get("x.jpg"), Some(Bucket::Errors));
        assert_eq!(get("a.jpg"), None);
        assert_eq!(get("c.jpg"), None);
    }

    #[test]
    fn unclear_pairs_use_fine_stage() {
        // dHash distance 8: above "sure" (3), below "maybe" (12) -> the fine check decides.
        let v = [mk("p.jpg", 1, "h1", Some(0), false), mk("q.jpg", 2, "h2", Some(0xFF), false)];
        let items: Vec<Item> = v.iter().map(|(f, a)| Item { file: f, analysis: a }).collect();
        let close = build(&items, 6, &|idx| vec![Some([1, 0, 0, 0]); idx.len()]);
        assert_eq!(close.len(), 1);
        assert_eq!(close[0].bucket, Bucket::Similar);
        let far = build(&items, 6, &|idx| idx.iter().map(|i| Some(if *i == 0 { [0u64; 4] } else { [u64::MAX; 4] })).collect());
        assert!(far.is_empty());
    }
}
