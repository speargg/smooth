//! Clipboard history is a regular settings page. No secondary popup or event loop for UI.
use super::*;
use smooth_compose::Bitmap;
use std::rc::Rc;
use Style::*;

const TYPES: [&str; 4] = ["All types", "Text", "Images", "Files"];
const ENTRY: i32 = 100;
const COPY: i32 = 500;

#[derive(Default)]
pub(super) struct Page {
    rows: Vec<(store::Item, String)>,
    pub query: String,
    pub searching: bool,
    kind: u32,
    day: String,
    oldest: bool,
    detail: Option<store::Item>,
    description: String,
    image: Option<Rc<Bitmap>>,
    pub previous: i32,
    pub status: &'static str,
}

fn thumbnail(item: &store::Item) -> Option<Rc<Bitmap>> {
    if item.kind != clip::IMAGE {
        return None;
    }
    let dib = clip::preview(item)?;
    let (w, h, start) = clip::dib(&dib)?;
    let mut pixels = vec![0; w as usize * h as usize * 4];
    let stride = w as usize * 4;
    for (row, line) in pixels.chunks_exact_mut(stride).enumerate() {
        let y = if dib[11] & 128 == 0 { h as usize - 1 - row } else { row };
        let off = start + y * stride;
        line.copy_from_slice(&dib[off..off + stride]);
        for px in line.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
    }
    Some(Bitmap::new(w as _, h as _, pixels))
}
impl Page {
    pub fn reload(&mut self) {
        let mut cache: std::collections::HashMap<_, _> = self.rows.drain(..).map(|(i, s)| (i.path, s)).collect();
        self.rows = store::entries(&store::dir())
            .into_iter()
            .take(300)
            .map(|i| {
                let label = cache.remove(&i.path).unwrap_or_else(|| clip::description(&i, false).split_whitespace().collect::<Vec<_>>().join(" "));
                (i, label)
            })
            .collect();
        if !self.rows.iter().any(|(i, _)| i.date.starts_with(&self.day)) {
            self.day.clear();
        }
        if self.detail.as_ref().is_some_and(|d| !self.rows.iter().any(|(i, _)| d.path == i.path)) {
            self.close_detail();
        }
    }
    fn results(&self) -> Vec<usize> {
        let q = self.query.to_lowercase();
        let mut ids: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, (i, title))| {
                (self.kind == 0 || i.kind == self.kind || self.kind == clip::IMAGE && i.kind == clip::PNG)
                    && i.date.starts_with(&self.day)
                    && (i.date.contains(&q) || title.to_lowercase().contains(&q))
            })
            .map(|(j, _)| j)
            .collect();
        if self.oldest {
            ids.reverse();
        }
        ids
    }
    pub fn has_detail(&self) -> bool {
        self.detail.is_some()
    }
    pub fn close_detail(&mut self) -> bool {
        self.image = None;
        self.description.clear();
        self.status = "";
        self.detail.take().is_some()
    }
    pub fn picture(&self, item: &panel::Item) -> bool {
        if item.style != Card {
            return false;
        }
        if let Some(b) = &self.image {
            if composition::record(composition::Draw::Icon(b.clone(), item.r)) {
                return true;
            }
        }
        text("Image preview unavailable", item.r, 2, 7, 1);
        true
    }
    pub fn build(&self, p: &mut Panel) {
        if let Some(item) = &self.detail {
            p.section(&item.date);
            p.pair([(6, "Copy", "Ctrl+C".into(), false), (7, "Delete", "Delete".into(), false)]);
            if !self.status.is_empty() {
                p.hint(self.status);
            }
            if self.image.is_some() {
                p.add(rect(18, p.y, 342, p.y + 272), 0, Card, "", false);
                p.gap(280);
            }
            for line in self.description.lines().take(150) {
                let mut chars = line.chars().peekable();
                loop {
                    let chunk: String = chars.by_ref().take(65).collect();
                    p.add(rect(20, p.y, 340, p.y + 21), 0, Text, chunk, false);
                    p.gap(21);
                    if chars.peek().is_none() {
                        break;
                    }
                }
            }
            return;
        }
        let on = history::active();
        p.detailed_toggle(1, "Clipboard history", if on { "Saving locally on this PC" } else { "Capture paused. Stored entries remain available." }, on);
        let search = if self.searching {
            format!("{}|", self.query)
        } else if self.query.is_empty() {
            "Search text, files or date".into()
        } else {
            self.query.clone()
        };
        p.add(rect(18, p.y, 275, p.y + 38), 2, Field, search, self.searching);
        p.add(rect(279, p.y, 342, p.y + 38), 5, Button, "Clear all", false);
        p.gap(44);
        for (x, id, name) in
            [(18, 3, TYPES[self.kind as usize]), (127, 4, if self.day.is_empty() { "All dates" } else { &self.day }), (236, 8, if self.oldest { "Oldest first" } else { "Newest first" })]
        {
            p.add(rect(x, p.y, x + 106, p.y + 34), id, Button, name, false);
        }
        p.gap(40);
        let ids = self.results();
        p.section(format!("{} entries    {}", ids.len(), self.status));
        if ids.is_empty() {
            p.hint(if self.rows.is_empty() { "No clipboard entries yet" } else { "No matching entries" });
        }
        for j in ids {
            let (i, label) = &self.rows[j];
            let y = p.y;
            p.add(rect(18, y, 317, y + 50), ENTRY + j as i32, Value, label, false);
            p.items.last_mut().unwrap().value = i.date.clone();
            p.add(rect(320, y, 342, y + 50), COPY + j as i32, Icon, "\u{e8c8}", false);
            p.gap(56);
        }
    }
}

unsafe fn confirm(h: HWND, prompt: &str) -> bool {
    panel::modal(h, true);
    let ok = MessageBoxW(h, wide(prompt).as_ptr(), w!("Clipboard history"), MB_YESNO | MB_DEFBUTTON2) == IDYES;
    panel::modal(h, false);
    ok
}

impl Shell {
    pub(super) unsafe fn clipboard_action(&mut self, id: i32, _pos: POINT) {
        let page = &mut self.clipboard;
        let h = self.h;
        page.searching = id == 2;
        page.status = "";
        match id {
            1 => {
                let enabling = !history::active();
                let prompt = "Save text, images and file paths locally? Passwords may be included.";
                if enabling && !confirm(h, prompt) {
                    return;
                }
                if !history::toggle(h) {
                    page.status = "Could not change capture settings";
                }
            }
            2 => {}
            3 => {
                let options = TYPES.map(String::from);
                actions::choose(CLIP, id, options.to_vec(), page.kind as _);
            }
            4 => {
                let mut days = vec![String::from("All dates")];
                days.extend(page.rows.iter().map(|(i, _)| i.date[..10].to_string()));
                days.dedup();
                let index = days.iter().position(|d| d == &page.day).unwrap_or(0);
                actions::choose(CLIP, id, days, index);
            }
            5 => {
                if !confirm(h, "Delete all stored entries, including hidden results?") {
                    return;
                }
                for entry in store::entries(&store::dir()) {
                    if std::fs::remove_file(entry.path).is_err() {
                        page.status = "Some entries could not be removed";
                    }
                }
                page.reload();
            }
            7 => {
                if let Some(item) = &page.detail {
                    if std::fs::remove_file(&item.path).is_err() {
                        page.status = "Delete failed";
                        return;
                    }
                    page.close_detail();
                    page.reload();
                    self.scroll = page.previous;
                    self.requested = Some(self.scroll);
                    self.focus = 0;
                }
                return;
            }
            8 => page.oldest = !page.oldest,
            6 | COPY.. => {
                let item = if id == 6 { page.detail.as_ref() } else { page.rows.get((id - COPY) as usize).map(|v| &v.0) };
                if let Some(item) = item {
                    page.status = if history::copy(h, item) { "Copied to clipboard" } else { "Could not copy. Try again." };
                }
                return;
            }
            ENTRY.. => {
                if let Some((item, _)) = page.rows.get((id - ENTRY) as usize) {
                    page.previous = self.scroll;
                    page.description = clip::description(item, true);
                    page.image = thumbnail(item);
                    page.detail = Some(item.clone());
                    self.focus = 6;
                }
            }
            _ => return,
        }
        self.request_scroll(0);
    }
}

impl Page {
    pub fn fixture(&mut self) {
        self.rows = [
            (clip::TEXT, "Project notes for the design review", "2026-07-14  15:18:00"),
            (clip::IMAGE, "Image", "2026-07-14  14:25:00"),
            (clip::FILES, "Documents / Report.pdf", "2026-07-13  11:15:00"),
            (clip::PNG, "PNG image", "2026-07-12  10:30:00"),
            (clip::TEXT, "Review the release checklist", "2026-07-11  12:00:00"),
        ]
        .into_iter()
        .map(|(kind, label, date)| (store::Item { kind, path: Default::default(), date: date.into(), bytes: 0 }, label.into()))
        .collect();
    }
}

#[test]
fn filters_and_sort() {
    let mut p = Page::default();
    p.fixture();
    p.query = "REVIEW".into();
    assert_eq!(p.results(), vec![0, 4]);
    p.query.clear();
    p.kind = clip::IMAGE;
    p.oldest = true;
    assert_eq!(p.results(), vec![3, 1]);
    p.day = "2026-07-14".into();
    assert_eq!(p.results(), vec![1]);
    let mut body = Panel::default();
    p.build(&mut body);
    assert!(body.items.iter().any(|i| i.id == ENTRY + 1));
    assert!(body.items.iter().any(|i| i.id == COPY + 1));
}

#[test]
fn inline_history_detail() {
    let root = store::dir().join("inline");
    let mut image = vec![0; 44];
    image[0] = 40;
    image[4] = 1;
    image[8] = 1;
    image[12] = 1;
    image[14] = 32;
    store::save(&root, clip::IMAGE, &image).unwrap();
    let item = store::entries(&root).pop().unwrap();
    let mut s = Shell { page: CLIP, scroll: 30, preview: true, ..Default::default() };
    s.clipboard.rows.push((item, "Image".into()));
    unsafe {
        s.clipboard_action(ENTRY, NIL);
        s.layout(620);
    }
    assert!(s.clipboard.has_detail() && s.clipboard.image.is_some());
    assert_eq!(s.clipboard.previous, 30);
    assert!(s.can_back());
    assert!(s.body.items.iter().any(|i| i.id == 6));
    assert!(s.clipboard.close_detail());
    std::fs::remove_file(&s.clipboard.rows[0].0.path).unwrap();
    std::fs::remove_dir(root).unwrap();
}

impl Page {
    pub(super) fn select(&mut self, id: i32, index: usize, item: &str) {
        match id {
            3 if index < TYPES.len() => self.kind = index as _,
            4 => self.day = if index == 0 { String::new() } else { item.into() },
            _ => {}
        }
    }
}
