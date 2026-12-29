//! Culling review: every judged photo as a tile on the left, the chosen one large on the right.
//! Each photo is marked ✓ (keep → `selected`) or ✗ (sort out → `rejected/<reason>`); TidyFrame's
//! measurement sets the first mark, the user decides. Keys: arrows / Page / Home / End move,
//! J or Y = keep, N = sort out (both go on to the next photo), Space toggles and goes on; H / D brighten or
//! darken the large view, L / R turn it by 90° (display only, the files stay as they are).
//! Images are decoded on background threads, so moving through the photos stays fluid.
use crate::config::{Bucket, Lang};
use crate::hashing;
use crate::pipeline::ReviewItem;
use crate::plan::PlannedMove;
use crate::quality::{self, CullSettings, Reason};
use crate::theme;
use eframe::egui::{self, Color32, Key, Stroke, Vec2};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};

/// Long side of the large view's texture.
const BIG: u32 = 2048;
/// Long side of a tile's texture.
const SMALL: u32 = 220;
const TILE_W: f32 = 150.0;
const TILE_H: f32 = 140.0;
const GAP: f32 = 8.0;

// On photos, the same in every theme.
const GREEN: Color32 = Color32::from_rgb(60, 190, 90);
const RED: Color32 = Color32::from_rgb(225, 70, 70);

struct Job {
    path: PathBuf,
    thumb: PathBuf,
    /// 0 = tile, 1 = large view, 2 = full resolution (zoomed in).
    kind: u8,
}

type Done = (PathBuf, u8, Option<egui::ColorImage>);

/// Background decoding. Jobs are taken newest first, so what is on screen now comes first.
struct Loader {
    queue: Arc<(Mutex<Vec<Job>>, Condvar)>,
    done: Arc<Mutex<Vec<Done>>>,
    pending: HashSet<(PathBuf, u8)>,
}

fn to_color(img: &image::DynamicImage) -> egui::ColorImage {
    let rgba = img.to_rgba8();
    egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw())
}

fn load(job: &Job) -> Option<egui::ColorImage> {
    if job.kind == 0 {
        if let Ok(t) = image::open(&job.thumb) {
            return Some(to_color(&t.thumbnail(SMALL, SMALL)));
        }
    }
    let img = hashing::load(&job.path).ok()?;
    if job.kind == 0 {
        hashing::save_thumb(&img, &job.path, &job.thumb);
    }
    let edge = match job.kind {
        0 => SMALL,
        1 => BIG,
        _ => 8192,
    };
    let small = if img.width().max(img.height()) > edge { img.thumbnail(edge, edge) } else { img };
    Some(to_color(&hashing::upright(small, hashing::orientation(&job.path))))
}

impl Loader {
    fn new(ctx: egui::Context, threads: usize) -> Self {
        let queue: Arc<(Mutex<Vec<Job>>, Condvar)> = Arc::new((Mutex::new(Vec::new()), Condvar::new()));
        let done: Arc<Mutex<Vec<Done>>> = Arc::new(Mutex::new(Vec::new()));
        for _ in 0..threads {
            let (q, d, c) = (queue.clone(), done.clone(), ctx.clone());
            std::thread::spawn(move || loop {
                let job = {
                    let (m, cv) = &*q;
                    let mut g = m.lock().unwrap();
                    loop {
                        if let Some(j) = g.pop() {
                            break j;
                        }
                        g = cv.wait(g).unwrap();
                    }
                };
                let img = load(&job);
                d.lock().unwrap().push((job.path, job.kind, img));
                c.request_repaint();
            });
        }
        Loader { queue, done, pending: HashSet::new() }
    }

    fn request(&mut self, item: &ReviewItem, kind: u8) {
        if !self.pending.insert((item.path.clone(), kind)) {
            return;
        }
        let (m, cv) = &*self.queue;
        let mut q = m.lock().unwrap();
        // Scrolling fast leaves old requests behind: drop the oldest.
        if q.len() > 160 {
            for j in q.drain(..40) {
                self.pending.remove(&(j.path, j.kind));
            }
        }
        q.push(Job { path: item.path.clone(), thumb: item.thumb.clone(), kind });
        cv.notify_one();
    }

    fn take(&mut self) -> Vec<Done> {
        let v: Vec<Done> = std::mem::take(&mut *self.done.lock().unwrap());
        for (p, kind, _) in &v {
            self.pending.remove(&(p.clone(), *kind));
        }
        v
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Rejected,
    Kept,
}

/// What the view asks the window to do.
pub enum Action {
    None,
    /// Back to the overview (marks stay).
    Close,
    /// "Finish review": move the photos now.
    Finish,
}

pub struct Review {
    pub items: Vec<ReviewItem>,
    /// true = keep (✓), false = sort out (✗).
    pub keep: Vec<bool>,
    /// Marked by the user: thresholds no longer change these.
    manual: Vec<bool>,
    /// Thresholds the marks come from; the sliders change them and judge again at once.
    pub settings: CullSettings,
    /// The user moved a slider (the window then uses these thresholds for the next analysis).
    pub tuned: bool,
    show_tune: bool,
    sel: usize,
    filter: Filter,
    /// Scroll so the selection is visible (after a key press).
    follow: bool,
    scroll_y: f32,
    view_h: f32,
    small: HashMap<PathBuf, Option<egui::TextureHandle>>,
    big: HashMap<PathBuf, egui::TextureHandle>,
    /// Pixels of the large views, to show them brighter or darker.
    big_src: HashMap<PathBuf, Arc<egui::ColorImage>>,
    /// Full-resolution texture (and pixels) of the chosen photo (only while zoomed in).
    full: Option<(PathBuf, egui::TextureHandle, Arc<egui::ColorImage>)>,
    /// Quarter turns clockwise per photo, set by hand when the automatic (EXIF) rotation is wrong.
    /// Display only.
    turn: HashMap<PathBuf, u8>,
    /// Display exposure in stops (0 = as shot); only the view, never the file.
    ev: f32,
    /// Texture with `ev` applied: (photo, full resolution?, ev, texture).
    exposed: Option<(PathBuf, bool, f32, egui::TextureHandle)>,
    /// Zoom of the large view (1 = fit) and shift of the photo, for the photo `zoom_for`.
    zoom: f32,
    pan: Vec2,
    zoom_for: usize,
    loader: Loader,
}

impl Review {
    pub fn new(ctx: &egui::Context, items: Vec<ReviewItem>, settings: CullSettings) -> Self {
        let keep = items.iter().map(|i| i.reason.is_none()).collect();
        let manual = vec![false; items.len()];
        let threads = (std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4) / 2).clamp(2, 4);
        Review { items, keep, manual, settings, tuned: false, show_tune: false, sel: 0, filter: Filter::All, follow: true, scroll_y: 0.0, view_h: 0.0, small: HashMap::new(), big: HashMap::new(), big_src: HashMap::new(), turn: HashMap::new(), full: None, ev: 0.0, exposed: None, zoom: 1.0, pan: Vec2::ZERO, zoom_for: usize::MAX, loader: Loader::new(ctx.clone(), threads) }
    }

    /// The user's own mark: thresholds no longer change it.
    fn set(&mut self, i: usize, keep: bool) {
        self.keep[i] = keep;
        self.manual[i] = true;
    }

    /// Judges every photo again with `self.settings` (measurements are kept, so this is instant).
    /// Photos the user marked by hand keep their mark.
    pub fn reapply(&mut self) {
        for (i, it) in self.items.iter_mut().enumerate() {
            let Some(q) = it.quality else { continue };
            let v = quality::verdict(&q, &self.settings);
            it.reason = v.as_ref().map(|v| v.0);
            it.detail = match v {
                Some((_, why)) => why,
                None => quality::values(&q),
            };
            if !self.manual[i] {
                self.keep[i] = it.reason.is_none();
            }
        }
    }

    /// Slider panel: criteria and thresholds; every change judges again at once.
    fn tune(&mut self, ui: &mut egui::Ui, l: Lang) {
        let tr = |de: &'static str, en: &'static str| if l == Lang::En { en } else { de };
        let q = self.items.get(self.sel).and_then(|it| it.quality);
        let before = self.settings;
        // Fixed columns: criterion | measure | slider | value | this photo. Every row lines up,
        // whatever the length of its texts.
        ui.set_width(TUNE_W);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(tr("Strenge", "Strictness")).color(theme::muted()));
            for (lv, name) in [(1u8, tr("locker", "loose")), (2, tr("normal", "normal")), (3, tr("streng", "strict"))] {
                if ui.add_sized([72.0, 24.0], egui::Button::new(name)).on_hover_text(tr("Alle Schwellen auf diese Strenge setzen", "Set every threshold to this strictness")).clicked() {
                    self.settings = self.settings.with_strictness(lv);
                }
            }
            if self.manual.iter().any(|m| *m) {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(tr("Handmarkierungen aufheben", "Clear manual marks")).on_hover_text(tr("Alle Bilder wieder nur nach den Schwellen markieren", "Mark every photo by the thresholds again")).clicked() {
                        self.manual.iter_mut().for_each(|m| *m = false);
                        self.reapply();
                    }
                });
            }
        });
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(4.0);
        let s = &mut self.settings;
        let head = |ui: &mut egui::Ui, t: &str, w: f32| {
            ui.add_sized([w, 16.0], egui::Label::new(egui::RichText::new(t).small().strong().color(theme::muted())));
        };
        egui::Grid::new("tune").num_columns(5).spacing([10.0, 8.0]).show(ui, |ui| {
            ui.label(egui::RichText::new(tr("KRITERIUM", "CRITERION")).small().strong().color(theme::muted()));
            ui.label(egui::RichText::new(tr("UNBRAUCHBAR, WENN", "UNUSABLE WHEN")).small().strong().color(theme::muted()));
            ui.label("");
            head(ui, tr("SCHWELLE", "THRESHOLD"), VAL_W);
            head(ui, tr("DIESES BILD", "THIS PHOTO"), THIS_W);
            ui.end_row();

            let mut sharp = s.min_sharp;
            tune_row(ui, Some((&mut s.blur, tr("Unscharf", "Blurred"))), tr("Schärfe unter", "sharpness below"),
                tr("Schärfe der schärfsten Bildstelle. Höher = strenger. Bilder mit weichen Kanten zählen bis zum 1,6-fachen.", "Sharpness of the sharpest region. Higher = stricter. Photos with soft edges count up to 1.6 times this."),
                &mut sharp, 2.0..=30.0, 0.5, 1, "", q.map(|q| format!("{:.1}", q.sharp)));
            if sharp != s.min_sharp {
                s.soft_sharp = sharp * 1.6;
                s.min_sharp = sharp;
            }
            tune_row(ui, None, tr("Kanten weicher als", "edges softer than"),
                tr("Kantensteilheit an der schärfsten Stelle (≈ 1 / Kantenbreite). Höher = strenger.", "Edge steepness in the sharpest region (≈ 1 / edge width). Higher = stricter."),
                &mut s.min_edge, 0.5..=1.4, 0.01, 2, "", q.map(|q| format!("{:.2}", q.edge)));
            tune_row(ui, Some((&mut s.shake, tr("Verwackelt", "Shaken"))), tr("Balance unter", "balance below"),
                tr("Weichste ÷ steilste Richtung. Kleiner = in eine Richtung verschmiert. Höher = mehr unscharfe Bilder gelten als verwackelt.", "Softest ÷ steepest direction. Small = smeared in one direction. Higher = more blurred photos count as shaken."),
                &mut s.shake_balance, 0.3..=0.95, 0.01, 2, "", q.map(|q| format!("{:.2}", q.motion)));
            tune_row(ui, Some((&mut s.dark, tr("Zu dunkel", "Too dark"))), tr("hellste 1 % unter", "brightest 1 % below"),
                tr("Selbst die hellsten Stellen bleiben unter diesem Wert (0–255). Höher = strenger.", "Even the brightest parts stay below this (0–255). Higher = stricter."),
                &mut s.dark_p99, 5.0..=150.0, 1.0, 0, "", q.map(|q| format!("{:.0}", q.p99)));
            let mut pct = s.bright_share * 100.0;
            tune_row(ui, Some((&mut s.bright, tr("Zu hell", "Too bright"))), tr("ausgefressen ab", "blown out from"),
                tr("Anteil der Pixel mit 250 oder mehr. Kleiner = strenger.", "Share of pixels at 250 or more. Smaller = stricter."),
                &mut pct, 5.0..=100.0, 1.0, 0, " %", q.map(|q| format!("{:.1} %", q.clipped * 100.0)));
            if pct != s.bright_share * 100.0 {
                s.bright_share = pct / 100.0;
            }
            tune_row(ui, Some((&mut s.misfire, tr("Fehlauslösung", "Misfire"))), tr("Streuung unter", "spread below"),
                tr("Wie stark die Helligkeit im Bild schwankt. Fast einfarbige Bilder liegen darunter. Höher = strenger.", "How much the brightness varies. Nearly single-coloured photos are below. Higher = stricter."),
                &mut s.flat_std, 1.0..=25.0, 0.5, 1, "", q.map(|q| format!("{:.1}", q.std)));
        });
        ui.add_space(4.0);
        ui.separator();
        ui.add(egui::Label::new(egui::RichText::new(tr("Änderungen wirken sofort. Von Hand markierte Bilder (J/Y/N, Klick) behalten deine Wahl. Die Schwellen gelten auch für die nächste Analyse.", "Changes apply at once. Photos you marked by hand (J/Y/N, click) keep your choice. The thresholds also apply to the next analysis.")).small().color(theme::muted())).wrap());
        if self.settings != before {
            self.tuned = true;
            self.reapply();
        }
    }

    /// Turns photo `i` by `d` quarter turns clockwise (3 = one to the left); view only.
    fn rotate(&mut self, i: usize, d: u8) {
        if let Some(it) = self.items.get(i) {
            let q = self.turn.entry(it.path.clone()).or_insert(0);
            *q = (*q + d) % 4;
            self.zoom = 1.0;
            self.pan = Vec2::ZERO;
        }
    }

    fn quarter(&self, i: usize) -> u8 {
        self.items.get(i).and_then(|it| self.turn.get(&it.path)).copied().unwrap_or(0)
    }

    /// (kept, sorted out)
    pub fn counts(&self) -> (usize, usize) {
        let k = self.keep.iter().filter(|k| **k).count();
        (k, self.keep.len() - k)
    }

    /// The moves of the review: ✓ → `selected`, ✗ → `rejected/<reason>` (by hand: `rejected/by_hand`).
    pub fn moves(&self, lang: Lang) -> Vec<PlannedMove> {
        self.items
            .iter()
            .zip(&self.keep)
            .map(|(it, &k)| {
                if k {
                    PlannedMove { from: it.path.clone(), bucket: Bucket::Selected, keep: None, group: None }
                } else {
                    let r = it.reason.unwrap_or(Reason::Manual);
                    PlannedMove { from: it.path.clone(), bucket: Bucket::Rejected, keep: None, group: Some(r.folder(lang).to_string()) }
                }
            })
            .collect()
    }

    fn visible(&self) -> Vec<usize> {
        (0..self.items.len())
            .filter(|&i| match self.filter {
                Filter::All => true,
                Filter::Rejected => !self.keep[i],
                Filter::Kept => self.keep[i],
            })
            .collect()
    }

    fn texture(&mut self, ctx: &egui::Context, i: usize) -> Option<egui::TextureHandle> {
        let p = &self.items[i].path;
        match self.small.get(p) {
            Some(t) => t.clone(),
            None => {
                let it = self.items[i].clone();
                self.loader.request(&it, 0);
                let _ = ctx;
                None
            }
        }
    }

    fn receive(&mut self, ctx: &egui::Context) {
        for (p, kind, img) in self.loader.take() {
            let src = if kind > 0 { img.clone().map(Arc::new) } else { None };
            let tex = img.map(|c| ctx.load_texture(format!("{kind}:{}", p.display()), c, egui::TextureOptions::LINEAR));
            if kind == 2 {
                if let (Some(t), Some(c)) = (tex.filter(|_| self.items.get(self.sel).is_some_and(|it| it.path == p)), src) {
                    self.full = Some((p, t, c));
                }
            } else if kind == 1 {
                if let (Some(t), Some(c)) = (tex, src) {
                    self.big.insert(p.clone(), t);
                    self.big_src.insert(p, c);
                }
            } else {
                self.small.insert(p, tex);
            }
        }
    }

    fn keys(&mut self, ctx: &egui::Context, vis: &[usize], cols: usize) {
        if vis.is_empty() || ctx.wants_keyboard_input() {
            return;
        }
        // If the selected photo dropped out of the view (filter), go on from where it stood,
        // not from the first photo.
        let pos = vis.iter().position(|&i| i == self.sel).unwrap_or_else(|| vis.iter().position(|&i| i > self.sel).unwrap_or(vis.len() - 1)) as isize;
        let n = vis.len() as isize;
        let mut step: Option<isize> = None;
        let mut mark: Option<bool> = None;
        let mut rot: Option<u8> = None;
        ctx.input_mut(|i| {
            let m = egui::Modifiers::NONE;
            // Down and up go photo by photo as well: a whole row at once skipped the photo beside.
            if i.consume_key(m, Key::ArrowRight) || i.consume_key(m, Key::ArrowDown) {
                step = Some(1);
            }
            if i.consume_key(m, Key::ArrowLeft) || i.consume_key(m, Key::ArrowUp) {
                step = Some(-1);
            }
            if i.consume_key(m, Key::PageDown) {
                step = Some(10 * cols as isize);
            }
            if i.consume_key(m, Key::PageUp) {
                step = Some(-10 * cols as isize);
            }
            if i.consume_key(m, Key::Home) {
                step = Some(-n);
            }
            if i.consume_key(m, Key::End) {
                step = Some(n);
            }
            if i.consume_key(m, Key::J) || i.consume_key(m, Key::Y) {
                mark = Some(true);
            }
            if i.consume_key(m, Key::N) {
                mark = Some(false);
            }
            if i.consume_key(m, Key::L) {
                rot = Some(3);
            }
            if i.consume_key(m, Key::R) {
                rot = Some(1);
            }
            if i.consume_key(m, Key::H) {
                self.ev = (self.ev + 0.5).min(4.0);
            }
            if i.consume_key(m, Key::D) {
                self.ev = (self.ev - 0.5).max(-4.0);
            }
        });
        if let Some(d) = rot {
            self.rotate(self.sel, d);
        }
        if let Some(k) = mark {
            self.set(self.sel, k);
            // On to the next photo (within the filter the marked one may disappear).
            let next = vis.get((pos + 1) as usize).copied();
            if let Some(nx) = next {
                self.sel = nx;
                self.follow = true;
            }
        }
        if let Some(s) = step {
            let p = (pos + s).clamp(0, n - 1) as usize;
            self.sel = vis[p];
            self.follow = true;
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, l: Lang) -> Action {
        let tr = |de: &'static str, en: &'static str| if l == Lang::En { en } else { de };
        let ctx = ui.ctx().clone();
        self.receive(&ctx);
        // Space always toggles the photo: take it before any widget sees it (a button clicked
        // earlier keeps the keyboard focus and would otherwise be pressed by Space).
        if !ctx.wants_keyboard_input() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Space)) {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
            if self.sel < self.keep.len() {
                // Like J/N: mark, then go on to the next photo of the current view (taken before
                // the toggle, because within a filter the toggled photo drops out of the view).
                let vis = self.visible();
                let next = vis.iter().position(|&i| i == self.sel).and_then(|p| vis.get(p + 1)).copied();
                self.set(self.sel, !self.keep[self.sel]);
                if let Some(nx) = next {
                    self.sel = nx;
                    self.follow = true;
                }
            }
        }
        let mut action = Action::None;
        let (kept, out) = self.counts();

        // Top bar
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(tr("Prüfen", "Review")).size(18.0).strong());
            ui.label(egui::RichText::new(format!("{kept} {}", tr("behalten", "kept"))).strong().color(theme::ok()));
            ui.label(egui::RichText::new(format!("{out} {}", tr("aussortiert", "sorted out"))).strong().color(theme::danger()));
            ui.separator();
            ui.selectable_value(&mut self.filter, Filter::All, format!("{} ({})", tr("Alle", "All"), self.items.len()));
            ui.selectable_value(&mut self.filter, Filter::Rejected, format!("{} ({out})", tr("Nur aussortierte", "Only sorted out")));
            ui.selectable_value(&mut self.filter, Filter::Kept, format!("{} ({kept})", tr("Nur behaltene", "Only kept")));
            ui.separator();
            ui.toggle_value(&mut self.show_tune, tr("Schwellen einstellen …", "Adjust thresholds …"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Plain words: the default font has no arrow or tick glyphs.
                let label = format!("{} ({kept} {} {}, {out} {} {})", tr("Prüfung abschließen", "Finish review"), tr("nach", "to"), Bucket::Selected.dir(l), tr("nach", "to"), Bucket::Rejected.dir(l));
                if theme::primary_button(ui, true, &label)
                    .on_hover_text(tr("Verschiebt jetzt: behaltene in den Ordner „verwendet“, aussortierte nach „aussortiert/<grund>“. Nichts wird gelöscht; „Letzten Lauf rückgängig“ holt alles zurück.", "Moves now: kept photos into “selected”, sorted-out ones into “rejected/<reason>”. Nothing is deleted; “Undo last run” brings everything back."))
                    .clicked()
                {
                    action = Action::Finish;
                }
                if theme::action_button_quiet(ui, true, tr("Zur Übersicht", "Back to the overview")).clicked() {
                    action = Action::Close;
                }
            });
        });
        // Key help on its own line, so it never runs into the buttons.
        ui.label(egui::RichText::new(tr("Pfeiltasten blättern · J/Y = behalten · N = aussortieren · Leertaste = umschalten und weiter · Strg+Mausrad = Zoom, ziehen = verschieben · H/D = heller/dunkler · L/R = drehen", "Arrow keys move · J/Y = keep · N = sort out · Space = toggle and next · Ctrl+wheel = zoom, drag = move · H/D = brighter/darker · L/R = turn")).small().color(theme::muted()));
        ui.add_space(6.0);
        if self.show_tune {
            // A window of its own that can be dragged anywhere; it starts at the right edge,
            // over the large photo, so the tile list stays free and keeps its full height.
            let mut open = true;
            let right_top = egui::pos2(ui.max_rect().right() - 8.0, ui.cursor().top());
            egui::Window::new(tr("Schwellen", "Thresholds"))
                .id(egui::Id::new("review_tune"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .pivot(egui::Align2::RIGHT_TOP)
                .default_pos(right_top)
                .constrain(true)
                .show(&ctx, |ui| self.tune(ui, l));
            if !open {
                self.show_tune = false;
            }
        }

        let vis = self.visible();
        if !vis.contains(&self.sel) {
            if let Some(&f) = vis.first() {
                self.sel = f;
                self.follow = true;
            }
        }
        let avail = ui.available_size();
        let cols = if avail.x > 900.0 { 2 } else { 1 };
        self.keys(&ctx, &vis, cols);
        let left_w = cols as f32 * (TILE_W + GAP) + 14.0;
        let row_h = TILE_H + GAP;

        ui.horizontal_top(|ui| {
            // Left: tiles, only the visible rows are drawn.
            ui.allocate_ui_with_layout(Vec2::new(left_w, avail.y - 8.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                let rows = vis.len().div_ceil(cols);
                let mut area = egui::ScrollArea::vertical().id_salt("review_tiles").auto_shrink([false, false]);
                // show_rows adds the item spacing to every row; without it the position of a
                // lower row came out too high, so going down the selection left the view.
                let stride = row_h + ui.spacing().item_spacing.y;
                if self.follow {
                    if let Some(p) = vis.iter().position(|&i| i == self.sel) {
                        // Keep the chosen photo in the middle, going up as well as down.
                        let top = (p / cols) as f32 * stride;
                        let max = (rows as f32 * stride - self.view_h).max(0.0);
                        let t = if self.view_h > 0.0 { top + row_h / 2.0 - self.view_h / 2.0 } else { top };
                        area = area.vertical_scroll_offset(t.clamp(0.0, max));
                    }
                    self.follow = false;
                } else if ui.rect_contains_pointer(ui.max_rect()) {
                    // Mouse wheel over the tiles scrolls them; taken here so it always works,
                    // whatever widget is under the pointer.
                    let wheel = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
                    if wheel != 0.0 {
                        let max = (rows as f32 * stride - self.view_h).max(0.0);
                        area = area.vertical_scroll_offset((self.scroll_y - wheel).clamp(0.0, max));
                    }
                }
                let out = area.show_rows(ui, row_h, rows, |ui, range| {
                    for r in range {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = GAP;
                            for c in 0..cols {
                                if let Some(&i) = vis.get(r * cols + c) {
                                    self.tile(ui, &ctx, i, l);
                                }
                            }
                        });
                    }
                });
                self.scroll_y = out.state.offset.y;
                self.view_h = out.inner_rect.height();
            });
            ui.separator();
            // Right: the chosen photo large.
            ui.vertical(|ui| self.large(ui, &vis, l));
        });
        action
    }

    fn tile(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, i: usize, l: Lang) {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(TILE_W, TILE_H), egui::Sense::click());
        let selected = i == self.sel;
        let p = ui.painter_at(rect.expand(2.0));
        p.rect_filled(rect, 8.0, if resp.hovered() { theme::button() } else { theme::surface() });
        p.rect_stroke(rect, 8.0, if selected { Stroke::new(3.0_f32, theme::blue()) } else { Stroke::new(1.0_f32, theme::border()) }, egui::StrokeKind::Inside);
        let img_rect = egui::Rect::from_min_size(rect.min + Vec2::new(6.0, 6.0), Vec2::new(TILE_W - 12.0, TILE_H - 34.0));
        match self.texture(ctx, i) {
            Some(t) => {
                let q = self.quarter(i);
                let sz = turned(t.size_vec2(), q);
                let k = (img_rect.width() / sz.x).min(img_rect.height() / sz.y);
                let r = egui::Rect::from_center_size(img_rect.center(), sz * k);
                paint_turned(&p, t.id(), r, q);
            }
            None => {
                p.text(img_rect.center(), egui::Align2::CENTER_CENTER, "…", egui::FontId::proportional(18.0), theme::muted());
            }
        }
        // Mark in the corner: green circle with a tick, red circle with a cross.
        let keep = self.keep[i];
        let badge_c = egui::pos2(img_rect.right() - 12.0, img_rect.top() + 12.0);
        badge(&p, badge_c, 11.0, keep, true);
        let it = &self.items[i];
        let name = it.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        p.text(egui::pos2(rect.center().x, rect.bottom() - 22.0), egui::Align2::CENTER_CENTER, &name, egui::FontId::proportional(12.0), theme::ink());
        let sub = if keep { String::new() } else { it.reason.unwrap_or(Reason::Manual).label() };
        let _ = l;
        p.text(egui::pos2(rect.center().x, rect.bottom() - 9.0), egui::Align2::CENTER_CENTER, sub, egui::FontId::proportional(11.0), theme::danger());
        let detail = it.detail.clone();
        if resp.clicked() {
            let on_badge = resp.interact_pointer_pos().map(|q| q.distance(badge_c) <= 14.0).unwrap_or(false);
            if on_badge {
                self.set(i, !keep);
            }
            self.sel = i;
        }
        resp.on_hover_text(detail);
    }

    fn large(&mut self, ui: &mut egui::Ui, vis: &[usize], l: Lang) {
        let tr = |de: &'static str, en: &'static str| if l == Lang::En { en } else { de };
        if vis.is_empty() {
            ui.label(egui::RichText::new(tr("Keine Bilder in dieser Auswahl.", "No photos in this selection.")).color(theme::muted()));
            return;
        }
        let i = self.sel;
        // The chosen photo first, then its neighbours (prefetch), keep only those in memory.
        let pos = vis.iter().position(|&x| x == i).unwrap_or(0);
        let near: Vec<usize> = [pos as isize + 2, pos as isize - 1, pos as isize + 1, pos as isize]
            .iter()
            .filter(|&&p| p >= 0 && (p as usize) < vis.len())
            .map(|&p| vis[p as usize])
            .collect();
        for &k in &near {
            if !self.big.contains_key(&self.items[k].path) {
                let it = self.items[k].clone();
                self.loader.request(&it, 1);
            }
        }
        let keep_paths: HashSet<PathBuf> = near.iter().map(|&k| self.items[k].path.clone()).collect();
        self.big.retain(|p, _| keep_paths.contains(p));
        self.big_src.retain(|p, _| keep_paths.contains(p));

        if self.zoom_for != i {
            self.zoom_for = i;
            self.zoom = 1.0;
            self.pan = Vec2::ZERO;
            self.full = None;
        }
        let avail = ui.available_size();
        let info_h = 70.0;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail.x, (avail.y - info_h).max(120.0)), egui::Sense::click_and_drag());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 6.0, Color32::from_rgb(16, 18, 22));
        let path = self.items[i].path.clone();
        let full = self.full.as_ref().filter(|(fp, _, _)| *fp == path).map(|(_, t, _)| t.clone());
        let use_full = full.is_some() && self.zoom > 1.2;
        let mut tex = full.clone().filter(|_| use_full).or_else(|| self.big.get(&path).cloned()).or_else(|| self.small.get(&path).cloned().flatten());
        // Brighter / darker view: a copy of the pixels with the exposure applied (cached per photo and value).
        if self.ev.abs() > 0.01 {
            let src = if use_full { self.full.as_ref().map(|f| f.2.clone()) } else { self.big_src.get(&path).cloned() };
            if let Some(src) = src {
                let hit = self.exposed.as_ref().filter(|(ep, ef, ev, _)| *ep == path && *ef == use_full && (*ev - self.ev).abs() < 1e-3).map(|e| e.3.clone());
                let t = hit.unwrap_or_else(|| {
                    let t = ui.ctx().load_texture("exposed", expose(&src, self.ev), egui::TextureOptions::LINEAR);
                    self.exposed = Some((path.clone(), use_full, self.ev, t.clone()));
                    t
                });
                tex = Some(t);
            }
        } else {
            self.exposed = None;
        }
        let area = rect.shrink(8.0);
        let mut img_rect = area;
        match tex {
            Some(t) => {
                let q = self.quarter(i);
                let sz = turned(t.size_vec2(), q);
                let fit = sz * (area.width() / sz.x).min(area.height() / sz.y);
                // Ctrl + mouse wheel: zoom around the mouse pointer; drag: move; double click: fit ↔ 100 %.
                let hover = resp.hover_pos();
                let mut z = self.zoom;
                if let Some(m) = hover {
                    // egui turns Ctrl + mouse wheel (and touchpad pinch) into a zoom factor.
                    let d = ui.input(|inp| inp.zoom_delta());
                    if (d - 1.0).abs() > 1e-4 {
                        z = (z * d).clamp(1.0, 16.0);
                        // Keep the point under the mouse in place.
                        let c = rect.center() + self.pan;
                        let q = (m - c) / self.zoom;
                        self.pan = (m - q * z) - rect.center();
                    }
                }
                if resp.double_clicked() {
                    // 100 %: one pixel of the full preview per screen pixel (estimated from the large view).
                    let native = full.as_ref().map(|f| turned(f.size_vec2(), q).x).unwrap_or(sz.x * if self.big.contains_key(&path) { 3.0 } else { 1.0 });
                    let target = (native / fit.x / ui.ctx().pixels_per_point()).max(1.0);
                    if self.zoom > 1.01 {
                        z = 1.0;
                        self.pan = Vec2::ZERO;
                    } else {
                        z = target;
                        if let Some(m) = resp.interact_pointer_pos() {
                            self.pan = (rect.center() - m) * (z - 1.0);
                        }
                    }
                }
                if resp.dragged() && z > 1.0 {
                    self.pan += resp.drag_delta();
                }
                self.zoom = z;
                let size = fit * z;
                // The photo may not be pushed out of the frame.
                let lim = ((size - area.size()) * 0.5).max(Vec2::ZERO);
                self.pan = self.pan.clamp(-lim, lim);
                if z <= 1.0 {
                    self.pan = Vec2::ZERO;
                }
                img_rect = egui::Rect::from_center_size(rect.center() + self.pan, size);
                paint_turned(&p, t.id(), img_rect, q);
                if z > 1.2 && full.is_none() {
                    let it = self.items[i].clone();
                    self.loader.request(&it, 2);
                }
                if z > 1.0 {
                    let txt = format!("{:.0} %  ·  {}", z * 100.0, tr("Doppelklick = ganzes Bild", "double click = whole photo"));
                    let pos = egui::pos2(area.left() + 10.0, area.bottom() - 10.0);
                    let g = p.layout_no_wrap(txt, egui::FontId::proportional(13.0), Color32::WHITE);
                    p.rect_filled(egui::Rect::from_min_size(pos - Vec2::new(6.0, g.size().y + 4.0), g.size() + Vec2::new(12.0, 8.0)), 6.0, Color32::from_black_alpha(160));
                    p.galley(pos - Vec2::new(0.0, g.size().y), g, Color32::WHITE);
                }
                if self.ev.abs() > 0.01 {
                    let txt = format!("{:+.1} EV  ({})", self.ev, tr("nur Ansicht", "view only"));
                    let g = p.layout_no_wrap(txt, egui::FontId::proportional(13.0), Color32::WHITE);
                    let pos = egui::pos2(area.left() + 10.0, area.top() + 10.0);
                    p.rect_filled(egui::Rect::from_min_size(pos - Vec2::splat(4.0), g.size() + Vec2::new(12.0, 8.0)), 6.0, Color32::from_black_alpha(160));
                    p.galley(pos + Vec2::new(2.0, 0.0), g, Color32::WHITE);
                }
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(if z > 1.0 { egui::CursorIcon::Grab } else { egui::CursorIcon::ZoomIn });
                }
            }
            None => {
                p.text(rect.center(), egui::Align2::CENTER_CENTER, tr("wird geladen …", "loading …"), egui::FontId::proportional(16.0), Color32::from_gray(180));
            }
        }
        // On the photo only the current decision: green tick or red cross; a click switches it.
        let keep = self.keep[i];
        let r = 26.0;
        let c = egui::pos2(img_rect.right().min(area.right()) - r - 14.0, img_rect.top().max(area.top()) + r + 14.0);
        let mresp = ui
            .interact(egui::Rect::from_center_size(c, Vec2::splat(2.0 * r)), ui.id().with("mark"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tr("Klicken zum Umschalten · J/Y = behalten · N = aussortieren", "Click to switch · J/Y = keep · N = sort out"));
        p.circle_filled(c, r + 3.0, Color32::from_black_alpha(110));
        badge(&p, c, r, keep, true);
        if mresp.clicked() {
            self.set(i, !keep);
        }
        // Turn left / right (when the automatic rotation got it wrong); view only.
        let rr = 17.0;
        // Left button: clockwise arrow, turns right; right button: counter-clockwise, turns left.
        for (k, (d, tip)) in [(1u8, tr("90° nach rechts drehen (R) – nur Ansicht", "Turn 90° right (R) – view only")), (3u8, tr("90° nach links drehen (L) – nur Ansicht", "Turn 90° left (L) – view only"))].into_iter().enumerate() {
            let bc = egui::pos2(area.left() + 14.0 + rr + k as f32 * (2.0 * rr + 8.0), area.bottom() - 46.0 - rr);
            let br = ui
                .interact(egui::Rect::from_center_size(bc, Vec2::splat(2.0 * rr)), ui.id().with(("turn", k)), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(tip);
            p.circle_filled(bc, rr, if br.hovered() { Color32::from_black_alpha(200) } else { Color32::from_black_alpha(140) });
            turn_icon(&p, bc, rr * 0.5, d == 1);
            if br.clicked() {
                self.rotate(i, d);
            }
        }
        // Info line below.
        let it = &self.items[i];
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(it.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).strong().size(15.0));
            ui.label(egui::RichText::new(format!("{}/{}", pos + 1, vis.len())).color(theme::muted()));
            if keep {
                ui.label(egui::RichText::new(tr("behalten", "keep").to_string()).strong().color(theme::ok()));
            } else {
                ui.label(egui::RichText::new(format!("{}: {}", tr("aussortieren", "sort out"), it.reason.unwrap_or(Reason::Manual).label())).strong().color(theme::danger()));
            }
            if let Some(r) = it.reason.filter(|_| keep) {
                ui.label(egui::RichText::new(format!("({}: {})", tr("Messung meinte", "measurement said"), r.label())).color(theme::muted()));
            }
        });
        let detail = it.detail.clone();
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(tr("Ansicht heller/dunkler", "View brighter/darker")).small().color(theme::muted()))
                .on_hover_text(tr("Nur die Anzeige, die Datei bleibt unverändert. Tasten: H = heller, D = dunkler. Hilft bei gewollt dunklen oder hellen Bildern: Details in Schatten und Lichtern prüfen.", "Only the view, the file stays unchanged. Keys: H = brighter, D = darker. Helps with deliberately dark or bright photos: check detail in shadows and highlights."));
            ui.add(egui::Slider::new(&mut self.ev, -4.0..=4.0).step_by(0.1).suffix(" EV"));
            if self.ev.abs() > 0.01 && ui.small_button(tr("zurücksetzen", "reset")).clicked() {
                self.ev = 0.0;
            }
            ui.label(egui::RichText::new(detail).small().color(theme::muted()));
        });
    }
}

/// Size of a texture after `q` quarter turns.
fn turned(sz: Vec2, q: u8) -> Vec2 {
    if q % 2 == 1 { Vec2::new(sz.y, sz.x) } else { sz }
}

/// Paints the texture into `rect` turned by `q` quarter turns clockwise.
fn paint_turned(p: &egui::Painter, tex: egui::TextureId, rect: egui::Rect, q: u8) {
    let uv = [egui::pos2(0.0, 0.0), egui::pos2(1.0, 0.0), egui::pos2(1.0, 1.0), egui::pos2(0.0, 1.0)];
    let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
    let mut mesh = egui::Mesh::with_texture(tex);
    for (k, c) in corners.iter().enumerate() {
        mesh.vertices.push(egui::epaint::Vertex { pos: *c, uv: uv[(k + 4 - q as usize % 4) % 4], color: Color32::WHITE });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    p.add(egui::Shape::mesh(mesh));
}

/// Width of the thresholds window's content and of its value columns.
const TUNE_W: f32 = 560.0;
const VAL_W: f32 = 72.0;
const THIS_W: f32 = 78.0;

/// One row of the thresholds grid: criterion (checkbox, or empty for a second measure of the
/// row above), measure, slider, exact value, and the chosen photo's measured value.
#[allow(clippy::too_many_arguments)]
fn tune_row(ui: &mut egui::Ui, check: Option<(&mut bool, &str)>, measure: &str, tip: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, step: f64, decimals: usize, suffix: &str, this: Option<String>) {
    let on = match check {
        Some((b, name)) => {
            ui.checkbox(b, name);
            *b
        }
        None => {
            ui.label("");
            true
        }
    };
    let tip_ui = |ui: &mut egui::Ui| {
        ui.set_max_width(300.0);
        ui.label(tip);
    };
    ui.add_enabled(on, egui::Label::new(measure)).on_hover_ui(tip_ui);
    ui.spacing_mut().slider_width = 150.0;
    ui.add_enabled(on, egui::Slider::new(v, range.clone()).step_by(step).show_value(false)).on_hover_ui(tip_ui);
    ui.add_enabled_ui(on, |ui| {
        ui.add_sized([VAL_W, 22.0], egui::DragValue::new(v).range(range).speed(step).fixed_decimals(decimals).suffix(suffix));
    });
    ui.add_sized([THIS_W, 22.0], egui::Label::new(egui::RichText::new(this.unwrap_or_else(|| "–".into())).monospace().color(theme::muted())));
    ui.end_row();
}

/// Round arrow (three quarters of a circle with a head): clockwise for "turn right".
fn turn_icon(p: &egui::Painter, c: egui::Pos2, r: f32, cw: bool) {
    let stroke = Stroke::new(2.0_f32, Color32::WHITE);
    // Screen y points down, so a growing angle runs clockwise.
    let s = if cw { 1.0 } else { -1.0 };
    // Three quarters of a circle that end at the top (-90°), so the arrow head sits on top.
    let a1 = -std::f32::consts::FRAC_PI_2;
    let a0 = a1 - s * 1.5 * std::f32::consts::PI;
    let pts: Vec<egui::Pos2> = (0..=24).map(|k| {
        let a = a0 + (a1 - a0) * k as f32 / 24.0;
        c + Vec2::new(a.cos(), a.sin()) * r
    }).collect();
    p.add(egui::Shape::line(pts, stroke));
    // Arrow head at the end of the arc, pointing along the turning direction.
    let e = c + Vec2::new(a1.cos(), a1.sin()) * r;
    let t = Vec2::new(-a1.sin(), a1.cos()) * s;
    let nrm = Vec2::new(a1.cos(), a1.sin());
    let h = 5.0;
    p.add(egui::Shape::convex_polygon(vec![e + t * h, e - t * h * 0.4 + nrm * h * 0.8, e - t * h * 0.4 - nrm * h * 0.8], Color32::WHITE, Stroke::NONE));
}

/// Copy of `src` with the exposure changed by `ev` stops (in linear light, so it looks like the
/// camera's exposure correction). Display only.
fn expose(src: &egui::ColorImage, ev: f32) -> egui::ColorImage {
    use rayon::prelude::*;
    let gain = 2f32.powf(ev);
    let lut: Vec<u8> = (0..256)
        .map(|v| {
            let c = v as f32 / 255.0;
            let lin = if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
            let l = (lin * gain).min(1.0);
            let out = if l <= 0.003_130_8 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
            (out * 255.0).round().clamp(0.0, 255.0) as u8
        })
        .collect();
    let mut img = src.clone();
    img.pixels.par_iter_mut().for_each(|p| {
        *p = Color32::from_rgb(lut[p.r() as usize], lut[p.g() as usize], lut[p.b() as usize]);
    });
    img
}

/// Round mark: green with a tick or red with a cross; `filled` = chosen, otherwise only a ring.
fn badge(p: &egui::Painter, c: egui::Pos2, r: f32, yes: bool, filled: bool) {
    let col = if yes { GREEN } else { RED };
    if filled {
        p.circle_filled(c, r, col);
    } else {
        p.circle_filled(c, r, Color32::from_black_alpha(140));
        p.circle_stroke(c, r - 1.0, Stroke::new(2.0_f32, col));
    }
    let s = Stroke::new((r / 6.0).max(2.0), if filled { Color32::WHITE } else { col });
    let k = r * 0.45;
    if yes {
        p.line_segment([c + Vec2::new(-k, 0.0), c + Vec2::new(-k * 0.3, k * 0.7)], s);
        p.line_segment([c + Vec2::new(-k * 0.3, k * 0.7), c + Vec2::new(k, -k * 0.6)], s);
    } else {
        p.line_segment([c + Vec2::new(-k, -k), c + Vec2::new(k, k)], s);
        p.line_segment([c + Vec2::new(-k, k), c + Vec2::new(k, -k)], s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(n: &str, r: Option<Reason>) -> ReviewItem {
        ReviewItem { path: PathBuf::from(n), reason: r, detail: String::new(), thumb: PathBuf::from("none.jpg"), quality: None }
    }

    #[test]
    fn marks_become_moves() {
        let ctx = egui::Context::default();
        let mut rv = Review::new(&ctx, vec![item("a.NEF", None), item("b.NEF", Some(Reason::Blurred)), item("c.NEF", None)], CullSettings::default());
        assert_eq!(rv.counts(), (2, 1));
        rv.keep[2] = false; // the user rejects c by hand
        rv.keep[1] = true; // and keeps b although it measured blurred
        let m = rv.moves(Lang::De);
        assert_eq!(m[0].bucket, Bucket::Selected);
        assert_eq!(m[1].bucket, Bucket::Selected);
        assert_eq!((m[2].bucket, m[2].group.as_deref()), (Bucket::Rejected, Some("manuell")));
        rv.keep[1] = false;
        assert_eq!(rv.moves(Lang::En)[1].group.as_deref(), Some("blurred"));
    }

    #[test]
    fn sliders_judge_again_but_keep_manual_marks() {
        let ctx = egui::Context::default();
        let q = |sharp: f32| quality::Quality { v: quality::VERSION, sharp, sharp_all: sharp, edge: 1.5, motion: 0.8, content: 0.8, mean: 120.0, std: 50.0, p01: 5.0, p99: 240.0, ..Default::default() };
        let mk = |n: &str, s: f32| ReviewItem { quality: Some(q(s)), ..item(n, None) };
        let mut rv = Review::new(&ctx, vec![mk("soft.NEF", 8.0), mk("ok.NEF", 14.0), mk("sharp.NEF", 40.0)], CullSettings::default());
        rv.reapply();
        assert_eq!(rv.keep, [false, true, true]);
        rv.set(0, true); // the user keeps the soft one
        rv.settings.min_sharp = 20.0; // stricter
        rv.reapply();
        assert_eq!(rv.keep, [true, false, true], "manual mark stays, ok.NEF is now too soft");
        assert_eq!(rv.items[1].reason, Some(Reason::Blurred));
        rv.settings.blur = false;
        rv.settings.shake = false;
        rv.reapply();
        assert_eq!(rv.keep, [true, true, true]);
    }

    #[test]
    fn exposure_brightens_and_darkens_but_keeps_black() {
        let src = egui::ColorImage::from_rgb([2, 1], &[0, 0, 0, 60, 120, 200]);
        let up = expose(&src, 1.0);
        let down = expose(&src, -1.0);
        assert_eq!(up.pixels[0], Color32::BLACK);
        assert!(up.pixels[1].r() > 60 && up.pixels[1].g() > 120 && up.pixels[1].b() > 200);
        assert!(down.pixels[1].r() < 60 && down.pixels[1].b() < 200);
        assert_eq!(expose(&src, 0.0).pixels, src.pixels);
    }

    #[test]
    fn turning_swaps_the_size_and_cycles() {
        assert_eq!(turned(Vec2::new(30.0, 20.0), 1), Vec2::new(20.0, 30.0));
        assert_eq!(turned(Vec2::new(30.0, 20.0), 2), Vec2::new(30.0, 20.0));
        let ctx = egui::Context::default();
        let mut rv = Review::new(&ctx, vec![item("a.NEF", None)], CullSettings::default());
        rv.rotate(0, 3);
        assert_eq!(rv.quarter(0), 3);
        rv.rotate(0, 1);
        assert_eq!(rv.quarter(0), 0);
    }
}
