//! Closing a popup that Windows never gave the focus. The same file in every app but Clips, where it comes from.

/// For this long after opening, another program may still be on its way to the front.
const SETTLING: u64 = 500;

/// What there is to see from outside the popup.
#[derive(Clone, Copy, Debug)]
pub struct Sight {
    pub now: u64,
    /// It's in view.
    pub open: bool,
    /// The window in front, and whether that's the popup.
    pub front: isize,
    pub ours: bool,
    /// A button of the mouse is down, or was since the last look, and the mouse isn't on the popup.
    pub down: bool,
    pub tapped: bool,
    pub beside: bool,
}

#[derive(Debug, PartialEq)]
pub enum Verdict {
    Go,
    Stay,
    /// There's nothing to watch any more.
    Over,
}

/// Windows doesn't always give the focus to a popup, and one that never had it never loses it either: it would stay until it's pressed.
/// So until it has it, it's looked at whether someone clicks beside it or another program comes to the front. Only then: nothing of
/// this runs while the popup is closed, or once it has the focus.
pub struct Watch {
    began: u64,
    /// How long after it came into view a click beside it doesn't count yet.
    patience: u64,
    /// When it was first in view.
    since: Option<u64>,
    front: isize,
    down: bool,
}

impl Watch {
    pub fn new(now: u64, patience: u64) -> Self {
        Self { began: now, patience, since: None, front: 0, down: true }
    }

    pub fn look(&mut self, sight: Sight) -> Verdict {
        let Sight { now, open, front, ours, .. } = sight;
        let was_down = std::mem::replace(&mut self.down, sight.down);
        if !open {
            // After a start it takes a moment to come into view.
            return if self.since.is_none() && now.saturating_sub(self.began) < 10_000 { Verdict::Stay } else { Verdict::Over };
        }
        let Some(since) = self.since else {
            // What was pressed before is what opened it.
            (self.since, self.front) = (Some(now), front);
            return Verdict::Stay;
        };
        if sight.beside && now.saturating_sub(since) >= self.patience && (sight.tapped || sight.down && !was_down) {
            return Verdict::Go;
        }
        // Nobody is in front for a moment whenever that changes.
        if front != 0 && front != self.front {
            self.front = front;
            if !ours && now.saturating_sub(since) > SETTLING {
                return Verdict::Go;
            }
        }
        Verdict::Stay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The popup is open, a window called 1 is in front, and the mouse is somewhere else.
    const CALM: Sight = Sight { now: 0, open: true, front: 1, ours: false, down: false, tapped: false, beside: true };

    /// Looks at one thing after another, 30 ms apart, and says after how many it goes or is over. The first is the moment it opens.
    fn watched(patience: u64, all: impl IntoIterator<Item = Sight>) -> Option<(usize, Verdict)> {
        let mut watch = Watch::new(0, patience);
        all.into_iter().enumerate().map(|(at, sight)| (at, watch.look(Sight { now: at as u64 * 30, ..sight }))).find(|(_, verdict)| *verdict != Verdict::Stay)
    }

    #[test]
    fn a_click_beside_it_closes_it() {
        assert_eq!(watched(0, vec![CALM; 20_000]), None, "nothing happens for ten minutes");
        let still = |many| std::iter::repeat_n(CALM, many);
        // Held for a while, or so short that it's up again by the next look.
        for click in [Sight { down: true, ..CALM }, Sight { tapped: true, ..CALM }] {
            assert_eq!(watched(0, still(5).chain([click])), Some((5, Verdict::Go)), "{click:?}");
            // On the popup itself it's for the popup, and then gives it the focus.
            assert_eq!(watched(0, still(5).chain([Sight { beside: false, ..click }, CALM])), None);
            // The second of a double click, and then a real one.
            assert_eq!(watched(400, still(5).chain([click]).chain(still(20))), None);
            assert_eq!(watched(400, still(5).chain([click]).chain(still(20)).chain([click])), Some((26, Verdict::Go)));
        }
        // The press that opened it doesn't count, however long it's held.
        let held = Sight { down: true, tapped: true, ..CALM };
        assert_eq!(watched(0, [held].into_iter().chain(vec![Sight { tapped: false, ..held }; 50]).chain([CALM])), None);
        // Nor does anything while it hasn't been drawn yet, but that isn't waited for without end.
        assert_eq!(watched(0, vec![Sight { open: false, tapped: true, ..CALM }; 40].into_iter().chain([held, CALM])), None);
        assert_eq!(watched(0, vec![Sight { open: false, ..CALM }; 400]), Some((334, Verdict::Over)));
        assert_eq!(watched(0, [CALM, Sight { open: false, ..CALM }]), Some((1, Verdict::Over)));
    }

    #[test]
    fn another_program_in_front_closes_it() {
        let front = |window| Sight { front: window, ..CALM };
        let since = |many| std::iter::repeat_n(CALM, many);
        assert_eq!(watched(0, since(40).chain([front(2)])), Some((40, Verdict::Go)));
        // Whoever comes to the front right after it opened was on the way there already.
        assert_eq!(watched(0, since(3).chain([front(2)]).chain(vec![front(2); 100])), None);
        // Nobody for a moment is nobody else, and the popup itself is no other program.
        assert_eq!(watched(0, since(40).chain([front(0), front(1)])), None);
        let own = Sight { front: 9, ours: true, ..CALM };
        assert_eq!(watched(0, since(40).chain([own, own])), None);
        assert_eq!(watched(0, since(40).chain([own, own, front(1)])), Some((42, Verdict::Go)));
    }
}
