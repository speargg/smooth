//! Match the Smooth settings grid in logical pixels, including hit areas.
use super::*;
use Style::*;

fn section(p: &mut Panel, title: &str) {
    p.add(rect(243, p.y + 8, 854, p.y + 36), 0, Heading, title, false);
    p.gap(36);
}

fn row(p: &mut Panel, title: &str, detail: &str, width: i32) -> i32 {
    let y = p.y + 3;
    let h = if detail.is_empty() { 44 } else { 56 };
    p.add(rect(242, y, 854, y + h), 0, Card, "", false);
    let end = 838 - width - 14;
    if detail.is_empty() {
        p.add(rect(258, y, end, y + h), 0, Text, title, false);
    } else {
        p.add(rect(258, y + 9, end, y + 29), 0, Text, title, false);
        p.add(rect(258, y + 29, end, y + 47), 0, Detail, detail, false);
    }
    p.gap(h + 6);
    y + h / 2
}

fn choices(p: &mut Panel, id: i32, title: &str, detail: &str, labels: &[&str], cell: i32, choice: i32) {
    let cell = composition::choice_width(labels, cell);
    let w = cell * labels.len() as i32;
    let y = row(p, title, detail, w);
    p.add(rect(838 - w, y - 17, 838, y + 17), 0, Well, "", false);
    for (i, label) in labels.iter().enumerate() {
        let i = i as i32;
        let x = 838 - w + 3 + cell * i;
        p.add(rect(x, y - 14, x + cell - 5, y + 14), id + i, Segment, label, i == choice);
    }
}

impl Shell {
    pub(super) fn appearance(&self, p: &mut Panel) {
        let a = &self.look;
        section(p, "Glass");
        choices(p, 10, "Theme", "", &["Dark", "Light", "Like Windows"], 109, a.theme);
        choices(p, 20, "Background", "Live blurs what is behind; wallpaper costs less", &["Live", "Wallpaper", "Solid"], 85, a.glass);
        let y = row(p, "Tint", "How strongly the glass is coloured", 230);
        p.add(rect(618, y - 15, 838, y + 15), 30, Slider, "Tint", false);
        let slider = p.items.last_mut().unwrap();
        slider.pos = a.tint - 30;
        slider.max = 65;
        let y = row(p, "Accent", "Automatic follows the wallpaper", 321);
        for (i, name) in ["Automatic", "As in Windows", "Blue", "Purple", "Pink", "Red", "Orange", "Yellow", "Green", "Teal"].iter().enumerate() {
            let i = i as i32;
            let x = 810 - (9 - i) * 31;
            p.add(rect(x, y - 13, x + 26, y + 13), 40 + i, Swatch, name, i == a.accent);
        }
        let y = row(p, "Typeface", "Name of an installed font; empty for the system one", 209);
        let value = match &self.font_edit {
            Some(s) => format!("{s}|"),
            None if a.font.is_empty() => "Segoe UI".into(),
            None => a.font.clone(),
        };
        p.add(rect(629, y - 17, 838, y + 17), 50, Field, value, self.font_edit.is_some());
        section(p, "Motion");
        choices(p, 60, "Character", "", &["Springy", "Calm"], 74, a.calm as i32);
        choices(p, 70, "Speed", "", &["Relaxed", "Normal", "Snappy"], 73, a.speed);
        if !composition::animations() {
            p.add(rect(246, p.y, 850, p.y + 36), 0, Detail, "Animation effects are switched off in Windows, so everything appears at once here too.", false);
            p.gap(36);
        }
    }
    pub(super) fn finish_font(&mut self) {
        if let Some(s) = self.font_edit.take() {
            self.look.font = s.trim().to_owned();
            self.changed();
        }
    }
    pub(super) fn set_look(&mut self, id: i32, value: i32) {
        let a = &mut self.look;
        match id {
            10..=12 => a.theme = id - 10,
            20..=22 => a.glass = id - 20,
            30 => a.tint = 30 + value.clamp(0, 65),
            40..=49 => a.accent = id - 40,
            50 => {
                self.font_edit.get_or_insert_with(|| a.font.clone());
                return;
            }
            60..=61 => a.calm = id == 61,
            70..=72 => a.speed = id - 70,
            _ => return,
        }
        self.changed()
    }
}

#[test]
fn appearance_controls() {
    let mut s = Shell { page: LOOK, preview: true, ..Default::default() };
    unsafe {
        s.layout(620);
    }
    assert_eq!(s.body.items.iter().filter(|i| i.id > 0).count(), 23);
    for id in [10, 21, 30, 49, 61, 72, 50] {
        assert!(s.body.items.iter().any(|i| i.id == id));
        s.set_look(id, 65);
    }
    s.font_edit = Some("  Arial  ".into());
    s.finish_font();
    let a = &s.look;
    assert_eq!((a.theme, a.glass, a.tint, a.accent, a.speed), (0, 1, 95, 9, 2));
    assert!(a.calm);
    assert_eq!(a.font, "Arial");
    let slider = s.body.items.iter().find(|i| i.id == 30).unwrap();
    assert_eq!((slider.point_value(633), slider.point_value(823)), (0, 65));
    s.scroll = s.max_scroll;
    unsafe {
        s.layout(620);
    }
    assert!(s.body.items.last().unwrap().r.bottom <= s.clip.bottom);
}
