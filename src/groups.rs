//! Finds groups of images by their content and names them. Every image is compared with a
//! built-in vocabulary (`tools/clip/labels.tsv`, embedded as CLIP text vectors in
//! `clip_labels.bin`); the words are bundled into broad topics (documents, food, screens,
//! electronics, ...). An image joins a topic only when the model is sure enough. Images it is not
//! sure about are bundled by similarity (k-means): a uniform series still joins the topic its
//! centre clearly belongs to. A group exists only if enough photos form it; the rest stay put.
use crate::classify::DIM;
use crate::config::Lang;

const LABELS_TSV: &str = include_str!("../tools/clip/labels.tsv");
const LABELS_BIN: &[u8] = include_bytes!("clip_labels.bin");
/// At most this many clusters for the images without a sure topic.
const MAX_K: usize = 40;
/// CLIP's logit scale: turns cosine similarities into probabilities.
const SCALE: f32 = 100.0;
/// An image (or a cluster centre) joins a topic from this probability on.
const SURE: f32 = 0.6;
/// Share of people/children from which a person in front of a scene decides the group.
const PERSON: f32 = 0.025;
/// A cluster of unsure images counts as a series from this mean similarity on.
const SERIES: f32 = 0.8;

/// A group found in the images.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// Proposed folder name (in the chosen language).
    pub name: String,
    /// Indices into the embeddings passed to [`find`], surest first.
    pub members: Vec<usize>,
    /// Mean topic probability of the members (0..1); higher = surer.
    pub cohesion: f32,
}

struct Label {
    #[cfg_attr(not(test), allow(dead_code))]
    en: String,
    topic: usize,
    v: Vec<f32>,
}

struct Vocab {
    labels: Vec<Label>,
    /// Topic names (english, german).
    topics: Vec<(String, String)>,
}

fn vocab() -> &'static Vocab {
    static V: std::sync::OnceLock<Vocab> = std::sync::OnceLock::new();
    V.get_or_init(|| {
        let floats: Vec<f32> = LABELS_BIN.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
        let mut topics: Vec<(String, String)> = Vec::new();
        let labels = LABELS_TSV
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
            .zip(floats.as_chunks::<DIM>().0)
            .map(|(l, v)| {
                let c: Vec<&str> = l.split('\t').collect();
                let en = c[0].replace(' ', "_");
                let te = c.get(3).filter(|s| !s.is_empty()).map(|s| s.replace(' ', "_")).unwrap_or_else(|| en.clone());
                let td = c.get(4).filter(|s| !s.is_empty()).map(|s| s.to_string()).unwrap_or_else(|| te.clone());
                let topic = topics.iter().position(|t| t.0 == te).unwrap_or_else(|| {
                    topics.push((te, td));
                    topics.len() - 1
                });
                Label { en, topic, v: v.to_vec() }
            })
            .collect();
        Vocab { labels, topics }
    })
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn normalise(v: &mut [f32]) {
    let n = dot(v, v).sqrt().max(1e-6);
    v.iter_mut().for_each(|x| *x /= n);
}

/// Most likely topic of an (image or centre) vector: (topic, probability).
fn topic_of(v: &[f32]) -> (usize, f32) {
    let voc = vocab();
    let logits: Vec<f32> = voc.labels.iter().map(|l| SCALE * dot(v, &l.v)).collect();
    let max = logits.iter().copied().fold(f32::MIN, f32::max);
    let mut per = vec![0f32; voc.topics.len()];
    let mut sum = 0f32;
    for (l, z) in voc.labels.iter().zip(&logits) {
        let e = (z - max).exp();
        per[l.topic] += e;
        sum += e;
    }
    per.iter_mut().for_each(|p| *p /= sum);
    let best = per.iter().copied().enumerate().fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
    // A person in the picture counts more than the place: "child on the beach" belongs to the
    // children, not to the beach. If the best topic is only a scene and people or children have a
    // clear share, the image goes to them (with the confidence of scene and person together).
    let topic = |name: &str| voc.topics.iter().position(|t| t.0 == name);
    let scene = ["beach", "nature", "buildings"].iter().filter_map(|n| topic(n)).any(|t| t == best.0);
    if scene {
        let person = ["children", "people"].iter().filter_map(|n| topic(n)).max_by(|&a, &b| per[a].total_cmp(&per[b]));
        if let Some(pt) = person.filter(|&pt| per[pt] >= PERSON) {
            return (pt, per[pt] + best.1);
        }
    }
    best
}

fn mean(emb: &[Vec<f32>], idx: &[usize]) -> Vec<f32> {
    let mut c = vec![0f32; DIM];
    idx.iter().for_each(|&i| c.iter_mut().zip(&emb[i]).for_each(|(c, v)| *c += v));
    normalise(&mut c);
    c
}

/// Spherical k-means with k-means++ start; deterministic (fixed seed).
fn kmeans(x: &[Vec<f32>], k: usize) -> Vec<usize> {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut c: Vec<Vec<f32>> = vec![x[0].clone()];
    let mut far: Vec<f32> = x.iter().map(|v| (1.0 - dot(v, &c[0])).max(0.0)).collect();
    while c.len() < k {
        let sum: f32 = far.iter().sum();
        if sum <= 0.0 {
            break;
        }
        let mut t = rnd() as f32 * sum;
        let pick = far.iter().position(|&d| {
            t -= d;
            t <= 0.0
        });
        let next = x[pick.unwrap_or(x.len() - 1)].clone();
        far.iter_mut().zip(x).for_each(|(f, v)| *f = f.min((1.0 - dot(v, &next)).max(0.0)));
        c.push(next);
    }
    let mut a = vec![0usize; x.len()];
    for _ in 0..30 {
        let mut changed = false;
        for (i, v) in x.iter().enumerate() {
            let best = (0..c.len()).max_by(|&p, &q| dot(v, &c[p]).total_cmp(&dot(v, &c[q]))).unwrap_or(0);
            changed |= a[i] != best;
            a[i] = best;
        }
        for (j, cj) in c.iter_mut().enumerate() {
            let mut s = vec![0f32; DIM];
            for (v, _) in x.iter().zip(&a).filter(|(_, &g)| g == j) {
                s.iter_mut().zip(v).for_each(|(s, v)| *s += v);
            }
            if s.iter().any(|&q| q != 0.0) {
                normalise(&mut s);
                *cj = s;
            }
        }
        if !changed {
            break;
        }
    }
    a
}

/// Finds and names the groups. Groups smaller than `max(3, n/200)` are dropped (their images
/// stay). Largest group first.
pub fn find(emb: &[Vec<f32>], lang: Lang) -> Vec<Group> {
    let n = emb.len();
    if n < 3 {
        return Vec::new();
    }
    let min_size = (n / 200).max(3);
    let voc = vocab();
    // (member, probability) per topic
    let mut by_topic: Vec<Vec<(usize, f32)>> = vec![Vec::new(); voc.topics.len()];
    let mut unsure = Vec::new();
    for (i, v) in emb.iter().enumerate() {
        let (t, p) = topic_of(v);
        if p >= SURE {
            by_topic[t].push((i, p));
        } else {
            unsure.push(i);
        }
    }
    // Uniform series among the unsure images join the topic of their centre.
    if unsure.len() >= min_size {
        let x: Vec<Vec<f32>> = unsure.iter().map(|&i| emb[i].clone()).collect();
        let k = ((x.len() as f64 / 2.0).sqrt().round() as usize).clamp(2, MAX_K).min(x.len());
        let a = kmeans(&x, k);
        for j in 0..k {
            let idx: Vec<usize> = (0..x.len()).filter(|&i| a[i] == j).map(|i| unsure[i]).collect();
            if idx.len() < min_size {
                continue;
            }
            let c = mean(emb, &idx);
            let uniform = idx.iter().map(|&i| dot(&emb[i], &c)).sum::<f32>() / idx.len() as f32;
            let (t, p) = topic_of(&c);
            if uniform >= SERIES && p >= SURE {
                by_topic[t].extend(idx.into_iter().map(|i| (i, p)));
            }
        }
    }
    let mut out: Vec<Group> = by_topic
        .into_iter()
        .enumerate()
        .filter(|(_, m)| m.len() >= min_size)
        .map(|(t, mut m)| {
            m.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            let cohesion = m.iter().map(|x| x.1).sum::<f32>() / m.len() as f32;
            let (en, de) = &voc.topics[t];
            let name = if lang == Lang::De { de.clone() } else { en.clone() };
            Group { name, members: m.into_iter().map(|x| x.0).collect(), cohesion }
        })
        .collect();
    out.sort_by(|a, b| b.members.len().cmp(&a.members.len()).then(a.name.cmp(&b.name)));
    out
}

/// Makes a user-typed group name safe as a folder name.
pub fn folder_name(s: &str) -> String {
    let t: String = s
        .trim()
        .trim_matches('.')
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' })
        .collect();
    let t = t.trim_matches(|c: char| c == '.' || c == ' ').to_string();
    if t.is_empty() { "group".into() } else { t }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(en: &str) -> Vec<f32> {
        vocab().labels.iter().find(|l| l.en == en).unwrap().v.clone()
    }

    fn near(base: &[f32], k: usize) -> Vec<f32> {
        let mut v: Vec<f32> = base.iter().enumerate().map(|(i, x)| x + if i % 7 == k % 7 { 0.002 } else { 0.0 }).collect();
        normalise(&mut v);
        v
    }

    #[test]
    fn vocabulary_loads_with_topics() {
        let v = vocab();
        assert!(v.labels.len() > 150);
        assert!(v.topics.iter().any(|t| t == &("documents".to_string(), "dokumente".to_string())));
        assert!(v.topics.len() < 30, "topics bundle the words");
        assert!((dot(&v.labels[0].v, &v.labels[0].v) - 1.0).abs() < 1e-3);
        assert_eq!(v.topics[topic_of(&label("receipt")).0].0, "documents");
        assert_eq!(v.topics[topic_of(&label("pizza")).0].0, "food");
    }

    #[test]
    fn finds_and_names_topic_groups() {
        let mut e: Vec<Vec<f32>> = (0..6).map(|k| near(&label("dog"), k)).collect();
        e.extend((0..6).map(|k| near(&label("cat"), k)));
        e.extend((0..9).map(|k| near(&label("circuit_board"), k)));
        e.extend((0..3).map(|k| near(&label("receipt"), k)));
        e.extend((0..2).map(|k| near(&label("invoice"), k)));
        e.push(near(&label("sunset"), 0)); // single image: too small for a group
        let g = find(&e, Lang::De);
        let names: Vec<_> = g.iter().map(|g| (g.name.as_str(), g.members.len())).collect();
        assert_eq!(names, [("tiere", 12), ("elektronik", 9), ("dokumente", 5)]);
        assert!(g[1].members.iter().all(|&i| (12..21).contains(&i)));
        assert_eq!(find(&e, Lang::En)[2].name, "documents");
        assert!(find(&e[..2], Lang::En).is_empty(), "too few images for a group");
    }

    #[test]
    fn folder_names_are_safe() {
        assert_eq!(folder_name(" Urlaub: 2024/Italien "), "Urlaub_ 2024_Italien");
        assert_eq!(folder_name("..."), "group");
    }
}
