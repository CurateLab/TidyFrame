use crate::config::Bucket;
use crate::hashing::{hamming, hamming_fine, Analysis};
use crate::log;
use crate::resources::Budget;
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
    /// Subfolder below the bucket: the content group (`subjects/<group>`) or, for similar
    /// images, the original's name (`similar_to_review/<original>`), so each set can be reviewed.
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

/// Folder name of a similar set: the original's file name without extension (e.g. `IMG_8517`).
fn set_name(original: &std::path::Path) -> String {
    let stem = original.file_stem().map(|s| s.to_string_lossy().trim_end_matches('.').to_string()).unwrap_or_default();
    if stem.is_empty() { "set".into() } else { stem }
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
    build_with(items, threshold, fine, &HashMap::new(), true, None)
}

/// RAW and JPEG of the same shot (same folder, same name, different extension) are never "similar".
fn same_shot(a: &std::path::Path, b: &std::path::Path) -> bool {
    a.parent() == b.parent() && a.file_stem().map(|s| s.to_ascii_lowercase()) == b.file_stem().map(|s| s.to_ascii_lowercase())
}

/// Like `build`; `rejected` maps item indices to the culling folder (`rejected/<reason>`). Those
/// images are planned there (after broken files and exact copies) and are never the original of
/// a similar set. `similar = false` skips the similarity step.
pub fn build_with(items: &[Item], threshold: u32, fine: FineHashes, rejected: &HashMap<usize, String>, similar: bool, budget: Option<&Budget>) -> Vec<PlannedMove> {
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

    // Culling: technically unusable photos
    let mut rej: Vec<(&usize, &String)> = rejected.iter().collect();
    rej.sort();
    for (&i, folder) in rej {
        if i < items.len() && !taken[i] {
            moves.push(PlannedMove { from: items[i].file.path.clone(), bucket: Bucket::Rejected, keep: None, group: Some(folder.clone()) });
            taken[i] = true;
        }
    }
    if !similar {
        moves.sort_by(|a, b| a.from.cmp(&b.from));
        return moves;
    }

    // Similar images (perceptual hash), only among the remaining images
    // Images with almost no structure (black, white, fog) have a nearly empty hash and would all look
    // alike; they are only ever grouped as exact copies.
    let flat = |h: u64| !(5..=59).contains(&h.count_ones());
    let cand: Vec<usize> = (0..items.len()).filter(|&i| !taken[i] && items[i].analysis.dhash.is_some_and(|h| !flat(h))).collect();
    // Similar pairs found (indices into `cand`). Groups are built from them without chaining.
    let mut links: Vec<(usize, usize)> = Vec::new();
    // Stage 3: coarse comparison finds the candidate pairs; stage 4 (fine hash) confirms each one.
    let sure = threshold / 2;
    let maybe = (threshold * 2).min(64);
    let hashes: Vec<u64> = cand.iter().map(|&i| items[i].analysis.dhash.unwrap()).collect();
    let classified: Vec<(usize, usize, bool)> = (0..hashes.len())
        .into_par_iter()
        .flat_map_iter(|a| {
            let ha = hashes[a];
            let hs = &hashes;
            // Hold a slot in the budget while this row is compared, so the CPU slider acts live.
            let permit = budget.map(|b| b.acquire());
            ((a + 1)..hs.len()).filter_map(move |b| {
                let _ = &permit;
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
    // Every pair must also pass the fine check: a near-equal coarse hash alone also matches
    // different pictures of plain scenes (sky, sea, night).
    let sure_n: Vec<&(usize, usize, bool)> = classified.iter().filter(|(_, _, s)| *s).collect();
    let unsure = &classified;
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
        for (a, b, _) in unsure {
            if let (Some(fa), Some(fb)) = (map.get(a), map.get(b)) {
                if hamming_fine(fa, fb) <= threshold * 4 && !same_shot(&items[cand[*a]].file.path, &items[cand[*b]].file.path) {
                    links.push((*a, *b));
                    accepted += 1;
                }
            }
        }
    }
    log::info(crate::tr!(
        "Ähnlichkeit: {} Bilder verglichen ({} strukturlose ausgelassen) · {} Kandidaten-Paare ({} davon grob fast gleich) fein geprüft, {} ähnlich",
        "Similarity: {} images compared ({} without structure left out) · {} candidate pairs ({} of them nearly equal at a glance) checked closely, {} similar",
        cand.len(),
        items.iter().filter(|it| it.analysis.dhash.is_some_and(flat)).count(),
        refined,
        sure_n.len(),
        accepted
    ));
    // Groups without chains: the best image of a group is its original, and only images that are
    // similar to that original ITSELF belong to it (A~B and B~C does not make C similar to A).
    // Originals are chosen in quality order; an image belongs to at most one group.
    let mut nb: Vec<Vec<usize>> = vec![Vec::new(); cand.len()];
    for &(a, b) in &links {
        nb[a].push(b);
        nb[b].push(a);
    }
    let mut order: Vec<usize> = (0..cand.len()).filter(|&a| !nb[a].is_empty()).collect();
    order.sort_by(|&a, &b| {
        if better(&items[cand[a]], &items[cand[b]]) {
            std::cmp::Ordering::Less
        } else if better(&items[cand[b]], &items[cand[a]]) {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
    let mut used = vec![false; cand.len()];
    for a in order {
        if used[a] {
            continue;
        }
        let members: Vec<usize> = nb[a].iter().copied().filter(|&b| !used[b]).collect();
        if members.is_empty() {
            continue;
        }
        used[a] = true;
        for b in members {
            used[b] = true;
            moves.push(PlannedMove {
                from: items[cand[b]].file.path.clone(),
                bucket: Bucket::Similar,
                keep: Some(items[cand[a]].file.path.clone()),
                group: Some(set_name(&items[cand[a]].file.path)),
            });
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

    /// A hash with structure (32 of 64 bits set), as real photos have.
    const B: u64 = 0x5555_5555_5555_5555;

    /// Fine hash with the first `k` bits set (k up to 256).
    fn fine_bits(k: u32) -> [u64; 4] {
        let mut f = [0u64; 4];
        for (j, w) in f.iter_mut().enumerate() {
            let n = k.saturating_sub(64 * j as u32).min(64);
            *w = if n == 64 { u64::MAX } else { (1u64 << n) - 1 };
        }
        f
    }

    #[test]
    fn exact_similar_broken() {
        let v = [
            mk("a.jpg", 1, "h1", Some(B), false),
            mk("a_copy.jpg", 2, "h1", Some(B), false),
            mk("b.jpg", 3, "h2", Some(B ^ 0b11), false),
            mk("c.jpg", 4, "h3", Some(!B), false),
            mk("x.jpg", 5, "h4", None, true),
        ];
        let items: Vec<Item> = v.iter().map(|(f, a)| Item { file: f, analysis: a }).collect();
        let m = build(&items, 6, &|idx| vec![Some([0; 4]); idx.len()]);
        let get = |n: &str| m.iter().find(|x| x.from == std::path::Path::new(n)).map(|x| x.bucket);
        assert_eq!(get("a_copy.jpg"), Some(Bucket::Duplicates));
        assert_eq!(get("b.jpg"), Some(Bucket::Similar));
        assert_eq!(get("x.jpg"), Some(Bucket::Errors));
        assert_eq!(get("a.jpg"), None);
        assert_eq!(get("c.jpg"), None);
        // Without a fine confirmation nothing is similar, even when the coarse hashes are close.
        let m = build(&items, 6, &|idx| vec![None; idx.len()]);
        assert!(m.iter().all(|x| x.bucket != Bucket::Similar));
    }

    #[test]
    fn rejected_are_planned_and_never_originals() {
        let v = [
            mk("a.jpg", 1, "h1", Some(B), false),
            mk("b.jpg", 2, "h2", Some(B ^ 0b1), false),
            mk("a_copy.jpg", 3, "h1", Some(B), false),
            mk("x.NEF", 4, "h4", Some(!B), false),
            mk("x.JPG", 5, "h5", Some(!B), false),
        ];
        let items: Vec<Item> = v.iter().map(|(f, a)| Item { file: f, analysis: a }).collect();
        let rej: HashMap<usize, String> = [(0, "blurred".to_string())].into();
        let m = build_with(&items, 6, &|idx| vec![Some([0; 4]); idx.len()], &rej, true, None);
        let get = |n: &str| m.iter().find(|x| x.from == std::path::Path::new(n)).cloned();
        let a = get("a.jpg").unwrap();
        assert_eq!((a.bucket, a.group.as_deref()), (Bucket::Rejected, Some("blurred")));
        // a is unusable: b is not "similar to a" and stays; the exact copy still goes to duplicates.
        assert!(get("b.jpg").is_none());
        assert_eq!(get("a_copy.jpg").unwrap().bucket, Bucket::Duplicates);
        // RAW + JPEG of the same shot are not similar.
        assert!(get("x.JPG").is_none() && get("x.NEF").is_none());
        // Without the similarity step nothing is similar.
        let m = build_with(&items, 6, &|idx| vec![Some([0; 4]); idx.len()], &HashMap::new(), false, None);
        assert!(m.iter().all(|x| x.bucket != Bucket::Similar));
    }

    #[test]
    fn flat_images_are_never_similar() {
        // Black or empty pictures: hashes with almost no bits set all look alike.
        let v = [mk("black1.jpg", 1, "h1", Some(0), false), mk("black2.jpg", 2, "h2", Some(0b1), false), mk("fog.jpg", 3, "h3", Some(0b101), false)];
        let items: Vec<Item> = v.iter().map(|(f, a)| Item { file: f, analysis: a }).collect();
        assert!(build(&items, 6, &|idx| vec![Some([0; 4]); idx.len()]).is_empty());
    }

    #[test]
    fn unclear_pairs_use_fine_stage() {
        // dHash distance 8: above "sure" (3), below "maybe" (12) -> the fine check decides.
        let v = [mk("p.jpg", 1, "h1", Some(B), false), mk("q.jpg", 2, "h2", Some(B ^ 0xFF), false)];
        let items: Vec<Item> = v.iter().map(|(f, a)| Item { file: f, analysis: a }).collect();
        let close = build(&items, 6, &|idx| vec![Some([1, 0, 0, 0]); idx.len()]);
        assert_eq!(close.len(), 1);
        assert_eq!(close[0].bucket, Bucket::Similar);
        let far = build(&items, 6, &|idx| idx.iter().map(|i| Some(if *i == 0 { [0u64; 4] } else { [u64::MAX; 4] })).collect());
        assert!(far.is_empty());
    }

    #[test]
    fn no_chains_and_one_folder_per_original() {
        // Neighbours are similar (coarse 3 bits, fine 20 bits apart), but every second step is not
        // (fine 40 > 24). Before, all five ended up in one group.
        let bits = |n: u32| if n == 0 { 0 } else { (1u64 << n) - 1 };
        let v = [
            mk("a.jpg", 1, "h1", Some(B ^ bits(0)), false),
            mk("b.jpg", 2, "h2", Some(B ^ bits(3)), false),
            mk("c.jpg", 3, "h3", Some(B ^ bits(6)), false),
            mk("d.jpg", 4, "h4", Some(B ^ bits(9)), false),
            mk("e.jpg", 5, "h5", Some(B ^ bits(12)), false),
        ];
        let items: Vec<Item> = v.iter().map(|(f, a)| Item { file: f, analysis: a }).collect();
        let m = build(&items, 6, &|idx| idx.iter().map(|i| Some(fine_bits(*i as u32 * 20))).collect());
        let keep = |n: &str| m.iter().find(|x| x.from == std::path::Path::new(n)).and_then(|x| x.keep.clone());
        // a (oldest) keeps only b, which is directly similar to it; c becomes the original of d.
        assert_eq!(keep("b.jpg"), Some(PathBuf::from("a.jpg")));
        assert_eq!(keep("c.jpg"), None);
        assert_eq!(keep("d.jpg"), Some(PathBuf::from("c.jpg")));
        assert_eq!(keep("e.jpg"), None);
        let b = m.iter().find(|x| x.from == std::path::Path::new("b.jpg")).unwrap();
        assert_eq!(b.group.as_deref(), Some("a"), "similar set folder named after the original");
    }
}
