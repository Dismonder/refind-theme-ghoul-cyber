//! Menu model: two rows (entries, tools), selection movement with wrap,
//! default selection and a countdown that any key cancels.

/// Which row holds the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Entries,
    Tools,
}

/// Keys the menu understands (the platform layer maps its own key codes to these).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Enter,
    Escape,
    Other,
}

/// What the caller has to do after a key or a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    /// Boot entry `n`.
    Boot(usize),
    /// Run tool `n`.
    Tool(usize),
    /// Return to the firmware.
    Exit,
}

#[derive(Debug, Clone)]
pub struct Menu {
    n_entries: usize,
    n_tools: usize,
    row: Row,
    index: usize,
    default: usize,
    countdown_ms: Option<u32>,
}

impl Menu {
    /// `default` is the entry selected at start and booted when the countdown ends.
    /// `timeout_secs`: `> 0` countdown, `0` no countdown, `< 0` boot the default at the first tick.
    pub fn new(n_entries: usize, n_tools: usize, default: usize, timeout_secs: i32) -> Self {
        let default = if default < n_entries { default } else { 0 };
        let countdown_ms = match timeout_secs {
            0 => None,
            s if s < 0 => Some(0),
            s => Some(s.unsigned_abs().saturating_mul(1000)),
        };
        Self {
            n_entries,
            n_tools,
            row: if n_entries == 0 && n_tools > 0 {
                Row::Tools
            } else {
                Row::Entries
            },
            index: default,
            default,
            // A countdown with nothing to boot would never do anything useful.
            countdown_ms: if n_entries == 0 { None } else { countdown_ms },
        }
    }

    /// Currently selected tile, or `None` when the menu is empty.
    pub fn selected(&self) -> Option<(Row, usize)> {
        let n = self.row_len(self.row);
        (n > 0).then_some((self.row, self.index))
    }

    /// Whole seconds left (rounded up), `None` when no countdown runs.
    pub fn countdown_secs(&self) -> Option<u32> {
        self.countdown_ms.map(|ms| ms.div_ceil(1000))
    }

    /// Stops the countdown (used after a failed or returned chainload).
    pub fn cancel_countdown(&mut self) {
        self.countdown_ms = None;
    }

    fn row_len(&self, r: Row) -> usize {
        match r {
            Row::Entries => self.n_entries,
            Row::Tools => self.n_tools,
        }
    }

    /// Any key cancels the countdown, then the key is applied.
    pub fn key(&mut self, k: Key) -> Action {
        self.countdown_ms = None;
        let n = self.row_len(self.row);
        match k {
            Key::Left if n > 0 => self.index = (self.index + n - 1) % n,
            Key::Right if n > 0 => self.index = (self.index + 1) % n,
            Key::Down => self.switch_row(Row::Tools),
            Key::Up => self.switch_row(Row::Entries),
            Key::Enter if n > 0 => {
                return match self.row {
                    Row::Entries => Action::Boot(self.index),
                    Row::Tools => Action::Tool(self.index),
                };
            }
            Key::Escape => return Action::Exit,
            _ => {}
        }
        Action::None
    }

    fn switch_row(&mut self, to: Row) {
        let n = self.row_len(to);
        if n == 0 || to == self.row {
            return;
        }
        self.row = to;
        self.index = self.index.min(n - 1);
    }

    /// Advances the countdown by `ms`; boots the default entry when it reaches zero.
    pub fn tick(&mut self, ms: u32) -> Action {
        let Some(left) = self.countdown_ms else {
            return Action::None;
        };
        if left <= ms {
            self.countdown_ms = None;
            self.row = Row::Entries;
            self.index = self.default;
            return Action::Boot(self.default);
        }
        self.countdown_ms = Some(left - ms);
        Action::None
    }
}

/// Text console: the entries are one list, so Up/Down walk it like Left/Right walk the tiles.
pub fn text_nav(k: Key) -> Key {
    match k {
        Key::Up => Key::Left,
        Key::Down => Key::Right,
        other => other,
    }
}

/// Text console: the digit `1`..`9` names entry `0`..`8` (when it exists).
pub fn digit_entry(c: char, n_entries: usize) -> Option<usize> {
    let i = (c.to_digit(10)? as usize).checked_sub(1)?;
    (i < n_entries && i < 9).then_some(i)
}

/// Resolves rEFInd's `default_selection`: a comma-separated list tried in order, each item being
/// `+` (the entry booted last time, `last` = its stored label), a 1-based position, a single
/// character (first letter of a label) or a case-insensitive part of a label. The first item that
/// hits wins; no hit, or no `default_selection`, selects the first entry.
/// (rEFInd's time-of-day ranges are not supported.)
pub fn default_index(sel: Option<&str>, labels: &[&str], last: Option<&str>) -> usize {
    let Some(sel) = sel else {
        return 0;
    };
    let lower = |s: &str| s.to_ascii_lowercase();
    for id in sel.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let hit = if id == "+" {
            last.filter(|l| !l.is_empty()).and_then(|l| {
                let l = lower(l);
                labels
                    .iter()
                    .position(|x| lower(x) == l)
                    .or_else(|| labels.iter().position(|x| lower(x).contains(&l)))
            })
        } else if let Ok(n) = id.parse::<usize>() {
            (1..=labels.len()).contains(&n).then(|| n - 1)
        } else if id.chars().count() == 1 {
            let c = lower(id);
            labels.iter().position(|x| lower(x).starts_with(&c))
        } else {
            let id = lower(id);
            labels.iter().position(|x| lower(x).contains(&id))
        };
        if let Some(i) = hit {
            return i;
        }
    }
    0
}

/// Icon name (`os_<name>.png`) for a loader directory such as `Microsoft` or `ubuntu`.
pub fn icon_name(dir: &str) -> alloc::string::String {
    let d = dir.to_ascii_lowercase();
    let name = match d.as_str() {
        "microsoft" => "win",
        "systemd" | "linux" => "linux",
        _ => &d,
    };
    alloc::format!("os_{name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_right_wrap_and_enter_boots_selection() {
        let mut m = Menu::new(3, 2, 0, 0);
        assert_eq!(m.key(Key::Left), Action::None);
        assert_eq!(m.selected(), Some((Row::Entries, 2)));
        m.key(Key::Right);
        assert_eq!(m.selected(), Some((Row::Entries, 0)));
        m.key(Key::Right);
        assert_eq!(m.key(Key::Enter), Action::Boot(1));
    }

    #[test]
    fn rows_switch_clamp_and_tools_run() {
        let mut m = Menu::new(5, 2, 4, 0);
        m.key(Key::Down);
        assert_eq!(
            m.selected(),
            Some((Row::Tools, 1)),
            "index clamped to the shorter row"
        );
        assert_eq!(m.key(Key::Enter), Action::Tool(1));
        m.key(Key::Up);
        assert_eq!(m.selected(), Some((Row::Entries, 1)));
        let mut only = Menu::new(2, 0, 0, 0);
        only.key(Key::Down);
        assert_eq!(
            only.selected(),
            Some((Row::Entries, 0)),
            "no tools row to move to"
        );
    }

    #[test]
    fn countdown_boots_default_and_any_key_cancels() {
        let mut m = Menu::new(3, 1, 2, 3);
        assert_eq!(m.countdown_secs(), Some(3));
        assert_eq!(m.tick(1000), Action::None);
        assert_eq!(m.countdown_secs(), Some(2));
        assert_eq!(m.tick(1999), Action::None);
        assert_eq!(m.countdown_secs(), Some(1));
        assert_eq!(m.tick(1), Action::Boot(2));
        assert_eq!(m.tick(5000), Action::None, "fires once");

        let mut c = Menu::new(3, 1, 0, 5);
        assert_eq!(c.key(Key::Other), Action::None);
        assert_eq!(c.countdown_secs(), None);
        assert_eq!(c.tick(60_000), Action::None);
    }

    #[test]
    fn timeouts_zero_negative_and_empty_menu() {
        assert_eq!(Menu::new(2, 0, 1, 0).countdown_secs(), None);
        assert_eq!(Menu::new(2, 0, 1, -1).tick(0), Action::Boot(1));
        let mut empty = Menu::new(0, 0, 0, 5);
        assert_eq!(empty.selected(), None);
        assert_eq!(empty.tick(10_000), Action::None);
        assert_eq!(empty.key(Key::Enter), Action::None);
        assert_eq!(empty.key(Key::Escape), Action::Exit);
        let tools_only = Menu::new(0, 2, 0, 0);
        assert_eq!(tools_only.selected(), Some((Row::Tools, 0)));
    }

    #[test]
    fn default_selection_forms() {
        let l = ["Windows 11 Gaming", "CachyOS", "Ubuntu"];
        assert_eq!(default_index(None, &l, None), 0);
        assert_eq!(default_index(Some("ubuntu"), &l, None), 2);
        assert_eq!(default_index(Some("2"), &l, None), 1);
        assert_eq!(default_index(Some("9"), &l, None), 0);
        assert_eq!(default_index(Some("nothing"), &l, None), 0);
        assert_eq!(default_index(Some(""), &l, None), 0);
        // One character: first letter of a label, but digits are positions.
        assert_eq!(default_index(Some("u"), &l, None), 2);
        assert_eq!(default_index(Some("c"), &l, None), 1);
    }

    #[test]
    fn default_selection_last_boot_and_lists() {
        let l = ["Alpha", "Beta", "Beta 2"];
        assert_eq!(
            default_index(Some("+"), &l, Some("Beta")),
            1,
            "exact label beats substring"
        );
        assert_eq!(default_index(Some("+"), &l, Some("beta 2")), 2);
        assert_eq!(default_index(Some("+"), &l, None), 0, "nothing stored yet");
        assert_eq!(
            default_index(Some("+"), &l, Some("Gone")),
            0,
            "stored entry vanished"
        );
        // The list falls through: "+" misses, the next item decides.
        assert_eq!(default_index(Some("+,Beta"), &l, Some("Gone")), 1);
        assert_eq!(default_index(Some("+ , 3"), &l, None), 2);
        assert_eq!(default_index(Some("zzz,alpha"), &l, None), 0);
        assert_eq!(default_index(Some("zzz,beta 2"), &l, None), 2);
    }

    #[test]
    fn text_menu_selection() {
        // Up/Down walk the list with wrap, Enter boots the selection, a key cancels the countdown.
        let mut m = Menu::new(3, 0, 0, 5);
        assert_eq!(m.key(text_nav(Key::Up)), Action::None);
        assert_eq!(m.selected(), Some((Row::Entries, 2)));
        assert_eq!(m.countdown_secs(), None);
        m.key(text_nav(Key::Down));
        m.key(text_nav(Key::Down));
        assert_eq!(m.key(text_nav(Key::Enter)), Action::Boot(1));
        assert_eq!(text_nav(Key::Escape), Key::Escape);
        // Digits.
        assert_eq!(digit_entry('1', 3), Some(0));
        assert_eq!(digit_entry('3', 3), Some(2));
        assert_eq!(digit_entry('4', 3), None, "no such entry");
        assert_eq!(digit_entry('0', 3), None);
        assert_eq!(digit_entry('x', 3), None);
        assert_eq!(digit_entry('9', 20), Some(8));
    }

    #[test]
    fn icon_names() {
        assert_eq!(icon_name("Microsoft"), "os_win");
        assert_eq!(icon_name("systemd"), "os_linux");
        assert_eq!(icon_name("Ubuntu"), "os_ubuntu");
    }
}
