use crate::config::Bucket;
use crate::hashing::{hamming, Analysis};
use crate::scan::FileEntry;
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedMove {
    pub from: PathBuf,
    pub bucket: Bucket,
    /// Das behaltene Original (nicht bei Fehlern).
    pub keep: Option<PathBuf>,
}

pub struct Item<'a> {
    pub file: &'a FileEntry,
    pub analysis: &'a Analysis,
}

/// Original = älteste Änderungszeit, dann kürzester Pfad, dann Pfad.
fn better(a: &Item, b: &Item) -> bool {
    (a.file.mtime, a.file.path.as_os_str().len(), &a.file.path)
        < (b.file.mtime, b.file.path.as_os_str().len(), &b.file.path)
}

pub fn build(items: &[Item], threshold: u32) -> Vec<PlannedMove> {
    let mut moves = Vec::new();
    let mut taken = vec![false; items.len()];

    // Defekte Dateien
    for (i, it) in items.iter().enumerate() {
        if it.analysis.broken {
            moves.push(PlannedMove { from: it.file.path.clone(), bucket: Bucket::Errors, keep: None });
            taken[i] = true;
        }
    }

    // Exakte Duplikate nach Inhalt
    let mut groups: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, it) in items.iter().enumerate() {
        if !taken[i] {
            groups.entry(it.analysis.blake3.as_str()).or_default().push(i);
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
                });
                taken[i] = true;
            }
        }
    }

    // Ähnliche (Perceptual Hash), nur unter den verbleibenden Bildern
    let cand: Vec<usize> = (0..items.len()).filter(|&i| !taken[i] && items[i].analysis.dhash.is_some()).collect();
    let mut parent: Vec<usize> = (0..cand.len()).collect();
    fn find(p: &mut Vec<usize>, x: usize) -> usize {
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
    // Paarvergleich parallel über alle Kerne; Zusammenführen danach seriell.
    let hashes: Vec<u64> = cand.iter().map(|&i| items[i].analysis.dhash.unwrap()).collect();
    let edges: Vec<(usize, usize)> = (0..hashes.len())
        .into_par_iter()
        .flat_map_iter(|a| {
            let ha = hashes[a];
            let hs = &hashes;
            ((a + 1)..hs.len()).filter(move |&b| hamming(ha, hs[b]) <= threshold).map(move |b| (a, b))
        })
        .collect();
    for (a, b) in edges {
        let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
        if ra != rb {
            parent[ra] = rb;
        }
    }
    let mut sim: HashMap<usize, Vec<usize>> = HashMap::new();
    for a in 0..cand.len() {
        let r = find(&mut parent, a);
        sim.entry(r).or_default().push(cand[a]);
    }
    for idxs in sim.values().filter(|g| g.len() > 1) {
        let best = *idxs.iter().reduce(|a, b| if better(&items[*b], &items[*a]) { b } else { a }).unwrap();
        for &i in idxs {
            if i != best {
                moves.push(PlannedMove {
                    from: items[i].file.path.clone(),
                    bucket: Bucket::Similar,
                    keep: Some(items[best].file.path.clone()),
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
            Analysis { size: 1, mtime, blake3: hash.into(), dhash: d, broken },
        )
    }

    #[test]
    fn exact_similar_broken() {
        let v = vec![
            mk("a.jpg", 1, "h1", Some(0), false),
            mk("a_copy.jpg", 2, "h1", Some(0), false),
            mk("b.jpg", 3, "h2", Some(0b11), false),
            mk("c.jpg", 4, "h3", Some(u64::MAX), false),
            mk("x.jpg", 5, "h4", None, true),
        ];
        let items: Vec<Item> = v.iter().map(|(f, a)| Item { file: f, analysis: a }).collect();
        let m = build(&items, 6);
        let get = |n: &str| m.iter().find(|x| x.from == PathBuf::from(n)).map(|x| x.bucket);
        assert_eq!(get("a_copy.jpg"), Some(Bucket::Duplicates));
        assert_eq!(get("b.jpg"), Some(Bucket::Similar));
        assert_eq!(get("x.jpg"), Some(Bucket::Errors));
        assert_eq!(get("a.jpg"), None);
        assert_eq!(get("c.jpg"), None);
    }
}
