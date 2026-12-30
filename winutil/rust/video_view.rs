//! Render with the same Panel, typography, palette and focus rings as Settings.
use super::*;
use Style::{Button, Card, Icon, Meter, Segment};

fn mb(bytes: f64) -> String {
    format!("{:.2} MB", bytes / 1e6)
}

fn preview(p: &Plan) -> String {
    if !p.error.is_empty() {
        return p.error.into();
    }
    if !p.warning.is_empty() {
        return p.warning.into();
    }
    if p.copy {
        return "Already fits · Clean copy without re-encoding".into();
    }
    let quality = match p.look {
        "soft" => "Soft",
        "blocky" => "Blocky",
        "ok" => "Slightly soft",
        _ => "Good",
    };
    format!("≈ {} · {}×{} · {:.1} fps · {} · {}", mb(p.estimate), p.dim.width, p.dim.height, p.fps, p.container.to_uppercase(), quality)
}

fn meter(p: &mut Panel, percent: f64) {
    p.add(rect(18, p.y, 342, p.y + 4), 0, Meter, "", false);
    p.items.last_mut().unwrap().pos = percent.round() as i32;
    p.gap(12);
}

fn pair(p: &mut Panel, a: (i32, &str), b: (i32, &str)) {
    for ((id, title), x) in [a, b].into_iter().zip([18, 182]) {
        p.add(rect(x, p.y, x + 160, p.y + 38), id, Button, title, false);
    }
    p.gap(44);
}

impl Page {
    fn field(&self, id: i32, current: &str) -> String {
        if let Some((_, text)) = self.edit.as_ref().filter(|(n, _)| *n == id) {
            format!("{text}│")
        } else {
            current.to_owned()
        }
    }

    fn controls(&self, p: &mut Panel, plans: &[Plan]) {
        let c = &self.choices;
        for (i, title) in ["Size limit", "Quality", "GIF"].into_iter().enumerate() {
            let x = 18 + i as i32 * 109;
            p.add(rect(x, p.y, x + 106, p.y + 36), 3 + i as i32, Segment, title, c.mode == i);
        }
        p.gap(42);
        let (labels, index) = self.menu(6).unwrap();
        let label = &labels[index];
        p.value(6, if c.mode == 1 { "Quality" } else { "Limit per file" }, label);
        if label.starts_with("Custom") {
            p.value(7, "Custom size in MB", self.field(7, &c.custom[(c.mode == 2) as usize]));
        }
        if self.clips.is_empty() {
            return;
        }
        let ready = plans.iter().filter(|v| v.error.is_empty()).count();
        if ready > 0 && !self.downloading {
            let title = if c.mode == 2 {
                "Make GIF"
            } else if plans.iter().all(|v| v.copy) {
                "Already fits · Copy"
            } else if plans.len() == 1 && plans[0].fits_already {
                "Shrink anyway"
            } else {
                "Shrink"
            };
            p.primary(18, if ready > 1 { format!("{title} · {ready} files") } else { title.into() });
        } else {
            if !self.downloading {
                p.hint(plans[0].error);
            }
        }
        let codec = if c.mode == 2 { "GIF" } else { ["H.264", "H.265", "AV1", "VP9"][self.codec] };
        p.value(17, if self.options { "Hide options" } else { "Options" }, format!("{} · {codec}", self.res));
        if !self.options {
            return;
        }
        if self.clips.len() == 1 {
            p.pair([(8, "Start", self.field(8, &self.trim[0]), false), (9, "End", self.field(9, &self.trim[1]), false)]);
            p.hint("Enter seconds or mm:ss and press Enter. Leave blank for the full clip.");
        }
        p.pair([(10, "Resolution", self.res.clone(), false), (11, "Frame rate", self.fps.clone(), false)]);
        if c.mode != 2 {
            p.pair([(12, "Codec", codec.into(), false), (13, "File type", self.container.to_uppercase(), false)]);
            p.toggle(14, "Remove sound", self.mute);
            if self.hardware == "CPU" {
                p.hint("Using CPU · Hardware acceleration unavailable for this codec");
            } else {
                let name = if self.hardware.is_empty() { "Detecting…" } else { &self.hardware };
                p.toggle(15, format!("Hardware acceleration · {name}"), c.gpu);
            }
        }
        p.toggle(16, "Automatically copy finished files", c.auto_copy);
    }

    fn layout(&self, p: &mut Panel) {
        if !self.message.is_empty() {
            let chars: Vec<_> = self.message.chars().collect();
            for line in chars.chunks(74) {
                p.hint(line.iter().collect::<String>());
            }
        }
        if self.needs_tools && !self.downloading && self.running.is_none() {
            p.button(2, "Download verified FFmpeg and ffprobe · 92 MB");
        }
        if self.reading.is_some() {
            p.hint(format!("Reading files…  {}", self.pending.len() + 1));
        }
        if self.clips.is_empty() {
            p.gap(12);
            p.add(rect(18, p.y, 342, p.y + 196), 1, Card, "Drop videos here", false);
            p.gap(214);
            p.hint("Discord, WhatsApp, email or GIF · Videos stay on this PC");
            p.hint("This page stays open while you switch windows.");
            if self.reading.is_some() || !self.retry.is_empty() {
                p.button(22, "Clear");
            }
            return;
        }

        let opts = self.batch.clone().unwrap_or_else(|| self.opts());
        let plans: Vec<_> = self.clips.iter().map(|c| plan(&c.info, &opts)).collect();
        let before: f64 = self.clips.iter().map(|c| c.info.bytes as f64).sum();
        let after: f64 = self
            .clips
            .iter()
            .zip(&plans)
            .map(|(c, plan)| c.output.as_ref().map(|o| o.bytes as f64).unwrap_or_else(|| if plan.copy || !plan.error.is_empty() { c.info.bytes as f64 } else { plan.estimate }))
            .sum();
        let ratio = 100. * after / before.max(1.);
        let done = self.clips.iter().filter(|c| c.output.is_some()).count();
        let busy = self.running.is_some() || self.batch.is_some();
        let approx = if done == self.clips.len() { "" } else { "≈ " };
        p.section(format!("{}   →   {approx}{}     {:+.0}%", mb(before), mb(after), ratio - 100.));
        meter(p, ratio);
        if busy {
            if let Some((i, _)) = &self.running {
                p.hint(format!("{} of {} · {}", i + 1, self.clips.len(), self.clips[*i].status));
                meter(p, self.clips[*i].fraction * 100.);
            }
            pair(p, (1, "Add videos"), (19, "Cancel"));
        } else if done == self.clips.len() {
            p.primary(20, if done == 1 { "Copy file".into() } else { format!("Copy {done} files") });
            pair(p, (21, "Another size"), (22, "New videos"));
            p.button(1, "Add videos");
        } else {
            if done > 0 {
                p.button(20, "Copy completed files");
            }
            self.controls(p, &plans);
            pair(p, (1, "Add videos"), (22, "Clear"));
        }
        p.section(if done > 0 { "Drag a finished file into a chat or copy it" } else { "Queue · Drop more files here" });
        for (i, (c, plan)) in self.clips.iter().zip(&plans).enumerate() {
            let id = ROW + i as i32 * 4;
            let y = p.y;
            let finished = c.output.is_some();
            let right = if finished {
                250
            } else if busy {
                342
            } else {
                318
            };
            p.add(rect(18, y, right, y + 78), id, Card, &c.info.name, finished);
            p.items.last_mut().unwrap().value = if c.status.is_empty() { preview(plan) } else { c.status.clone() };
            if finished {
                p.add(rect(252, y, 317, y + 36), id + 1, Button, "Copy", false);
                p.add(rect(252, y + 40, 317, y + 78), id + 2, Button, "Show in folder", false);
            }
            if !busy {
                p.add(rect(319, y + 19, 342, y + 59), id + 3, Icon, "\u{e711}", false);
            }
            p.gap(85);
        }
    }
}

pub(in crate::flyout) fn build(p: &mut Panel) {
    PAGE.with_borrow(|page| page.layout(p))
}

pub(in crate::flyout) fn draw(item: &panel::Item, hover: bool, focus: bool) -> bool {
    if item.style != Card {
        return false;
    }
    let r = item.r;
    fill(r, 14., if hover { 3 } else { 2 });
    if focus || hover {
        wu_round(&r, 14., 9, 1.5);
    }
    if item.id == 1 {
        let line = |y, h| rect(r.left, r.top + y, r.right, r.top + y + h);
        text("\u{e898}", line(36, 44), 7, 9, 1);
        text(&item.text, line(82, 32), 1, 6, 1);
        text("or click to choose files", line(116, 22), 3, 7, 1);
        return true;
    }
    PAGE.with_borrow(|page| {
        let Some(c) = page.clips.get(((item.id - ROW) / 4) as usize) else { return };
        let thumb = rect(r.left + 10, r.top + 13, r.left + 104, r.bottom - 13);
        if !c.thumb.as_ref().is_some_and(|b| composition::record(composition::Draw::Icon(b.clone(), thumb))) {
            text("\u{e714}", thumb, 7, 9, 1);
        }
        let line = |y| rect(r.left + 114, r.top + y, r.right - 8, r.top + y + 21);
        text(&item.text, line(6), 2, 6, 0);
        let i = &c.info;
        text(&format!("{} · {}×{} · {:.1} fps · {:.1}s · {}{}", mb(i.bytes as f64), i.width, i.height, i.fps, i.duration, i.codec, if i.hdr { " · HDR" } else { "" }), line(28), 3, 7, 0);
        text(&item.value, line(50), 3, if item.selected { 9 } else { 7 }, 0);
        if c.fraction > 0. && c.fraction < 1. {
            let end = r.left + 8 + ((r.right - r.left - 16) as f64 * c.fraction) as i32;
            fill(rect(r.left + 8, r.bottom - 4, end, r.bottom - 1), 1.5, 9);
        }
    });
    true
}
