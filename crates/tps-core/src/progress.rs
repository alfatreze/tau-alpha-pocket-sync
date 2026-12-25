//! What a long step looks like in the log window. A plugin can only add text there, never change it, so a step is one
//! line that grows: a sound wave as long as the work done.

/// The steps of a plan or an update, in the order they can come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Read,
    BackUp,
    Names,
    Covers,
    Library,
    Favorites,
    Lyrics,
}

impl Step {
    fn name(self) -> &'static str {
        match self {
            Step::Read => "Reading your music",
            Step::BackUp => "Backing up favorites",
            Step::Names => "Renaming files",
            Step::Covers => "Making covers",
            Step::Library => "Writing the library",
            Step::Favorites => "Carrying favorites over",
            Step::Lyrics => "Collecting lyrics",
        }
    }
}

/// Called with (step, done, total): with 0 done when a step starts, with `total` when it is finished.
pub type Progress<'a> = dyn FnMut(Step, usize, usize) + 'a;

/// Letters of a full wave: one row of Pocket Sync's window, whose font draws them wide.
const CELLS: usize = 24;
const WAVE: [char; 8] = ['▁', '▂', '▃', '▅', '▇', '▅', '▃', '▂'];

/// Draws steps with `print`, which adds text without a new line. A counted step is its name and a wave under it; any
/// other is a tick and its name, when it is done.
pub struct Drawing<P: FnMut(&str)> {
    print: P,
    /// The step whose wave is on the open line, and the letters it has so far.
    open: Option<(Step, usize)>,
}

impl<P: FnMut(&str)> Drawing<P> {
    pub fn new(print: P) -> Self {
        Drawing { print, open: None }
    }

    pub fn at(&mut self, step: Step, done: usize, total: usize) {
        if self.open.is_some_and(|(s, _)| s != step) {
            self.close();
        }
        if total <= 1 && self.open.is_none() && step != Step::Read {
            if done >= total {
                (self.print)(&format!("  ✓ {}\n", step.name()));
            }
            return;
        }
        let drawn = match self.open {
            Some((_, n)) => n,
            None => {
                (self.print)(&format!("  ♫ {}\n  ", step.name()));
                0
            }
        };
        let total = total.max(1);
        let want = done.min(total) * CELLS / total;
        if want > drawn {
            let more: String = (drawn..want).map(|i| WAVE[i % WAVE.len()]).collect();
            (self.print)(&more);
        }
        self.open = Some((step, want.max(drawn)));
        if done >= total {
            self.close();
        }
    }

    /// Ends the line of a wave, also of one that stopped halfway.
    pub fn close(&mut self) {
        if self.open.take().is_some() {
            (self.print)("\n");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(calls: &[(Step, usize, usize)]) -> (String, usize) {
        let (mut out, mut prints) = (String::new(), 0);
        let mut d = Drawing::new(|s: &str| {
            out.push_str(s);
            prints += 1;
        });
        for &(s, i, n) in calls {
            d.at(s, i, n);
        }
        d.close();
        (out, prints)
    }

    #[test]
    fn a_wave_grows_with_the_work() {
        // the reader is announced before the number of tracks is known
        let mut all = vec![(Step::Read, 0, 1)];
        all.extend((1..=16384).map(|i| (Step::Read, i, 16384)));
        let (out, prints) = drawn(&all);
        let full = "  ♫ Reading your music\n  ▁▂▃▅▇▅▃▂▁▂▃▅▇▅▃▂▁▂▃▅▇▅▃▂\n";
        assert_eq!(out, full);
        assert_eq!(prints, CELLS + 2, "a big library does not flood the host");
        assert_eq!(drawn(&[(Step::Read, 0, 1), (Step::Read, 3, 3)]).0, full);
        assert_eq!(drawn(&all[..1]).0, "  ♫ Reading your music\n  \n");
    }

    #[test]
    fn steps_that_are_not_counted_get_a_tick_when_done() {
        let (out, _) = drawn(&[
            (Step::Library, 0, 1),
            (Step::Library, 1, 1),
            (Step::Covers, 1, 2),
            (Step::Lyrics, 0, 1),
        ]);
        assert_eq!(
            out,
            "  ✓ Writing the library\n  ♫ Making covers\n  ▁▂▃▅▇▅▃▂▁▂▃▅\n"
        );
    }
}
