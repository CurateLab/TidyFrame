//! Culling review: every judged photo as a tile on the left, the chosen one large on the right.
//! Each photo is marked ✓ (keep → `selected`) or ✗ (sort out → `rejected/<reason>`); TidyFrame's
//! measurement sets the first mark, the user decides. Keys: arrows / Page / Home / End move,
//! J or Y = keep, N = sort out (both go on to the next photo), Space toggles.
//! Images are decoded on background threads, so moving through the photos stays fluid.
use crate::config::{Bucket, Lang};
use crate::hashing;
use crate::pipeline::ReviewItem;
use crate::plan::PlannedMove;
use crate::quality::Reason;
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
    sel: usize,
    filter: Filter,
    /// Scroll so the selection is visible (after a key press).
    follow: bool,
    scroll_y: f32,
    view_h: f32,
    small: HashMap<PathBuf, Option<egui::TextureHandle>>,
    big: HashMap<PathBuf, egui::TextureHandle>,
    /// Full-resolution texture of the chosen photo (only while zoomed in).
    full: Option<(PathBuf, egui::TextureHandle)>,
    /// Zoom of the large view (1 = fit) and shift of the photo, for the photo `zoom_for`.
    zoom: f32,
    pan: Vec2,
    zoom_for: usize,
    loader: Loader,
}

impl Review {
    pub fn new(ctx: &egui::Context, items: Vec<ReviewItem>) -> Self {
        let keep = items.iter().map(|i| i.reason.is_none()).collect();
        let threads = (std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4) / 2).clamp(2, 4);
        Review { items, keep, sel: 0, filter: Filter::All, follow: true, scroll_y: 0.0, view_h: 0.0, small: HashMap::new(), big: HashMap::new(), full: None, zoom: 1.0, pan: Vec2::ZERO, zoom_for: usize::MAX, loader: Loader::new(ctx.clone(), threads) }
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
            let tex = img.map(|c| ctx.load_texture(format!("{kind}:{}", p.display()), c, egui::TextureOptions::LINEAR));
            if kind == 2 {
                if let Some(t) = tex.filter(|_| self.items.get(self.sel).is_some_and(|it| it.path == p)) {
                    self.full = Some((p, t));
                }
            } else if kind == 1 {
                if let Some(t) = tex {
                    self.big.insert(p, t);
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
        let pos = vis.iter().position(|&i| i == self.sel).unwrap_or(0) as isize;
        let n = vis.len() as isize;
        let mut step: Option<isize> = None;
        let mut mark: Option<bool> = None;
        let mut toggle = false;
        ctx.input_mut(|i| {
            let m = egui::Modifiers::NONE;
            if i.consume_key(m, Key::ArrowRight) {
                step = Some(1);
            }
            if i.consume_key(m, Key::ArrowLeft) {
                step = Some(-1);
            }
            if i.consume_key(m, Key::ArrowDown) {
                step = Some(cols as isize);
            }
            if i.consume_key(m, Key::ArrowUp) {
                step = Some(-(cols as isize));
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
            if i.consume_key(m, Key::Space) {
                toggle = true;
            }
        });
        if toggle {
            self.keep[self.sel] = !self.keep[self.sel];
        }
        if let Some(k) = mark {
            self.keep[self.sel] = k;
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
        let mut action = Action::None;
        let (kept, out) = self.counts();

        // Top bar
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(tr("Prüfen", "Review")).size(18.0).strong());
            ui.label(egui::RichText::new(format!("{kept} {}", tr("behalten", "kept"))).strong().color(GREEN));
            ui.label(egui::RichText::new(format!("{out} {}", tr("aussortiert", "sorted out"))).strong().color(RED));
            ui.separator();
            ui.selectable_value(&mut self.filter, Filter::All, format!("{} ({})", tr("Alle", "All"), self.items.len()));
            ui.selectable_value(&mut self.filter, Filter::Rejected, format!("{} ({out})", tr("Nur aussortierte", "Only sorted out")));
            ui.selectable_value(&mut self.filter, Filter::Kept, format!("{} ({kept})", tr("Nur behaltene", "Only kept")));
            ui.separator();
            ui.label(egui::RichText::new(tr("Pfeiltasten blättern · J/Y = behalten · N = aussortieren · Leertaste = umschalten · Strg+Mausrad = Zoom, ziehen = verschieben", "Arrow keys move · J/Y = keep · N = sort out · Space = toggle · Ctrl+wheel = zoom, drag = move")).small().color(theme::MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = format!("{} ({kept} → {}, {out} → {})", tr("Prüfung abschließen", "Finish review"), Bucket::Selected.dir(l), Bucket::Rejected.dir(l));
                if theme::primary_button(ui, true, &label)
                    .on_hover_text(tr("Verschiebt jetzt: behaltene in den Ordner „verwendet“, aussortierte nach „aussortiert/<grund>“. Nichts wird gelöscht; „Letzten Lauf rückgängig“ holt alles zurück.", "Moves now: kept photos into “selected”, sorted-out ones into “rejected/<reason>”. Nothing is deleted; “Undo last run” brings everything back."))
                    .clicked()
                {
                    action = Action::Finish;
                }
                if ui.button(tr("Zur Übersicht", "Back to the overview")).clicked() {
                    action = Action::Close;
                }
            });
        });
        ui.add_space(6.0);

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
                if self.follow {
                    if let Some(p) = vis.iter().position(|&i| i == self.sel) {
                        let top = (p / cols) as f32 * row_h;
                        let target = if top < self.scroll_y {
                            Some(top)
                        } else if top + row_h > self.scroll_y + self.view_h && self.view_h > 0.0 {
                            Some(top + row_h - self.view_h)
                        } else {
                            None
                        };
                        if let Some(t) = target {
                            area = area.vertical_scroll_offset(t.max(0.0));
                        }
                    }
                    self.follow = false;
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
        p.rect_filled(rect, 8.0, if resp.hovered() { Color32::from_rgb(44, 48, 57) } else { theme::CARD });
        p.rect_stroke(rect, 8.0, if selected { Stroke::new(3.0_f32, theme::BLUE) } else { Stroke::new(1.0_f32, theme::BORDER) }, egui::StrokeKind::Inside);
        let img_rect = egui::Rect::from_min_size(rect.min + Vec2::new(6.0, 6.0), Vec2::new(TILE_W - 12.0, TILE_H - 34.0));
        match self.texture(ctx, i) {
            Some(t) => {
                let sz = t.size_vec2();
                let k = (img_rect.width() / sz.x).min(img_rect.height() / sz.y);
                let r = egui::Rect::from_center_size(img_rect.center(), sz * k);
                p.image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                p.text(img_rect.center(), egui::Align2::CENTER_CENTER, "…", egui::FontId::proportional(18.0), theme::MUTED);
            }
        }
        // Mark in the corner: green circle with a tick, red circle with a cross.
        let keep = self.keep[i];
        let badge_c = egui::pos2(img_rect.right() - 12.0, img_rect.top() + 12.0);
        badge(&p, badge_c, 11.0, keep, true);
        let it = &self.items[i];
        let name = it.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        p.text(egui::pos2(rect.center().x, rect.bottom() - 22.0), egui::Align2::CENTER_CENTER, &name, egui::FontId::proportional(12.0), Color32::from_gray(220));
        let sub = if keep { String::new() } else { it.reason.unwrap_or(Reason::Manual).label() };
        let _ = l;
        p.text(egui::pos2(rect.center().x, rect.bottom() - 9.0), egui::Align2::CENTER_CENTER, sub, egui::FontId::proportional(11.0), RED);
        if resp.clicked() {
            let on_badge = resp.interact_pointer_pos().map(|q| q.distance(badge_c) <= 14.0).unwrap_or(false);
            if on_badge {
                self.keep[i] = !keep;
            }
            self.sel = i;
        }
        resp.on_hover_text(&it.detail);
    }

    fn large(&mut self, ui: &mut egui::Ui, vis: &[usize], l: Lang) {
        let tr = |de: &'static str, en: &'static str| if l == Lang::En { en } else { de };
        if vis.is_empty() {
            ui.label(egui::RichText::new(tr("Keine Bilder in dieser Auswahl.", "No photos in this selection.")).color(theme::MUTED));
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
        let full = self.full.as_ref().filter(|(fp, _)| *fp == path).map(|(_, t)| t.clone());
        let tex = full.clone().filter(|_| self.zoom > 1.2).or_else(|| self.big.get(&path).cloned()).or_else(|| self.small.get(&path).cloned().flatten());
        let area = rect.shrink(8.0);
        let mut img_rect = area;
        match tex {
            Some(t) => {
                let sz = t.size_vec2();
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
                    let native = full.as_ref().map(|f| f.size_vec2().x).unwrap_or(sz.x * if self.big.contains_key(&path) { 3.0 } else { 1.0 });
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
                p.image(t.id(), img_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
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
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(if z > 1.0 { egui::CursorIcon::Grab } else { egui::CursorIcon::ZoomIn });
                }
            }
            None => {
                p.text(rect.center(), egui::Align2::CENTER_CENTER, tr("wird geladen …", "loading …"), egui::FontId::proportional(16.0), theme::MUTED);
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
            self.keep[i] = !keep;
        }
        // Info line below.
        let it = &self.items[i];
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(it.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).strong().size(15.0));
            ui.label(egui::RichText::new(format!("{}/{}", pos + 1, vis.len())).color(theme::MUTED));
            if keep {
                ui.label(egui::RichText::new(tr("behalten", "keep").to_string()).strong().color(GREEN));
            } else {
                ui.label(egui::RichText::new(format!("{}: {}", tr("aussortieren", "sort out"), it.reason.unwrap_or(Reason::Manual).label())).strong().color(RED));
            }
            if it.reason.is_some() && keep {
                ui.label(egui::RichText::new(format!("({}: {})", tr("Messung meinte", "measurement said"), it.reason.unwrap().label())).color(theme::MUTED));
            }
        });
        ui.label(egui::RichText::new(&it.detail).small().color(theme::MUTED));
    }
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
        ReviewItem { path: PathBuf::from(n), reason: r, detail: String::new(), thumb: PathBuf::from("none.jpg") }
    }

    #[test]
    fn marks_become_moves() {
        let ctx = egui::Context::default();
        let mut rv = Review::new(&ctx, vec![item("a.NEF", None), item("b.NEF", Some(Reason::Blurred)), item("c.NEF", None)]);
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
}
