//! Colours the user gave sidebar tabs, and keeping chrome readable on them.
//!
//! A tab's own colour (right click → "Tab colour…" / "Text colour…") wins
//! over its group's colour, which wins over the theme. `TabId`s do not
//! survive a restart, so a colour is also remembered by the folder the tab
//! was in when it was coloured: a tab that shows up in that folder later
//! takes it back. That covers an agent session reopened after a restart,
//! too: it reopens in the folder it ran in.
//!
//! Pure: no GUI, mux or terminal types beyond `TabId`.

use mux::tab::TabId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use window::color::LinearRgba;

/// A tab's own colours, as `#rrggbb`. `None` = inherit (group, then theme;
/// for text: whatever reads best on the row).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabColors {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fg: Option<String>,
}

impl TabColors {
    pub fn is_empty(&self) -> bool {
        self.bg.is_none() && self.fg.is_none()
    }
}

/// Most folders whose tab colour is remembered.
const MAX_DIRS: usize = 64;

#[derive(Debug, Default)]
pub(crate) struct TabColorStore {
    by_tab: HashMap<TabId, TabColors>,
    /// Remembered by folder, for the state file.
    by_dir: BTreeMap<String, TabColors>,
    /// Tabs `adopt` has already looked at: a folder colour is taken back
    /// once, when a tab first shows up, never again later.
    seen: HashSet<TabId>,
}

impl TabColorStore {
    pub(crate) fn with_dirs(by_dir: BTreeMap<String, TabColors>) -> Self {
        Self {
            by_dir,
            ..Self::default()
        }
    }

    pub(crate) fn by_dir(&self) -> &BTreeMap<String, TabColors> {
        &self.by_dir
    }

    pub(crate) fn get(&self, tab: TabId) -> Option<&TabColors> {
        self.by_tab.get(&tab)
    }

    /// Whether `adopt` still wants this tab's folder.
    pub(crate) fn needs_dir(&self, tab: TabId) -> bool {
        !self.seen.contains(&tab)
    }

    /// First sight of a tab: take back the colour remembered for its folder.
    /// `None` = folder not known yet; the tab is asked again next time.
    pub(crate) fn adopt(&mut self, tab: TabId, dir: Option<&str>) {
        if self.seen.contains(&tab) {
            return;
        }
        let Some(dir) = dir else { return };
        self.seen.insert(tab);
        if self.by_tab.contains_key(&tab) {
            return;
        }
        if let Some(colors) = self.by_dir.get(dir) {
            self.by_tab.insert(tab, colors.clone());
        }
    }

    /// The user coloured `tab`; remembered for `dir` as well. Returns whether
    /// the folder map changed (so the caller knows to save it).
    pub(crate) fn set(&mut self, tab: TabId, dir: Option<&str>, colors: TabColors) -> bool {
        self.seen.insert(tab);
        if colors.is_empty() {
            self.by_tab.remove(&tab);
        } else {
            self.by_tab.insert(tab, colors.clone());
        }
        let Some(dir) = dir.filter(|dir| !dir.is_empty()) else {
            return false;
        };
        let before = self.by_dir.get(dir).cloned();
        if colors.is_empty() {
            self.by_dir.remove(dir);
        } else {
            self.by_dir.insert(dir.to_string(), colors);
            while self.by_dir.len() > MAX_DIRS {
                // Arbitrary but bounded: drop the first other folder.
                let Some(drop) = self.by_dir.keys().find(|key| *key != dir).cloned() else {
                    break;
                };
                self.by_dir.remove(&drop);
            }
        }
        self.by_dir.get(dir) != before.as_ref()
    }

    /// Forget tabs that are gone. Folder colours stay.
    pub(crate) fn prune(&mut self, live: &[TabId]) {
        let live: HashSet<TabId> = live.iter().copied().collect();
        self.by_tab.retain(|tab, _| live.contains(tab));
        self.seen.retain(|tab| live.contains(tab));
    }
}

/// `#rrggbb` (or `#rgb`) to a colour; anything else is `None`.
pub(crate) fn parse_hex(text: &str) -> Option<LinearRgba> {
    let hex = text.trim().strip_prefix('#')?;
    // Checked first: slicing below is by byte.
    if !hex.is_ascii() {
        return None;
    }
    let byte = |s: &str| u8::from_str_radix(s, 16).ok();
    let (r, g, b) = match hex.len() {
        6 => (byte(&hex[0..2])?, byte(&hex[2..4])?, byte(&hex[4..6])?),
        3 => {
            let r = byte(&hex[0..1])?;
            let g = byte(&hex[1..2])?;
            let b = byte(&hex[2..3])?;
            (r * 17, g * 17, b * 17)
        }
        _ => return None,
    };
    Some(LinearRgba::with_srgba(r, g, b, 255))
}

/// The colours one tab row paints with: its own beat its group's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RowColors {
    pub bg: Option<LinearRgba>,
    pub fg: Option<LinearRgba>,
}

pub(crate) fn effective(own: Option<&TabColors>, group: Option<&str>) -> RowColors {
    let bg = own
        .and_then(|c| c.bg.as_deref())
        .or(group)
        .and_then(parse_hex);
    let fg = own.and_then(|c| c.fg.as_deref()).and_then(parse_hex);
    RowColors { bg, fg }
}

/// WCAG contrast between two colours.
pub(crate) fn contrast(a: LinearRgba, b: LinearRgba) -> f32 {
    let (a, b) = (a.relative_luminance(), b.relative_luminance());
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

const WHITE: LinearRgba = LinearRgba(1., 1., 1., 1.);
const BLACK: LinearRgba = LinearRgba(0., 0., 0., 1.);

/// `color`, pushed toward white or black (whichever end of the scale is
/// farther from `bg`) until it reaches `min_ratio` against `bg`. Keeps its
/// alpha. A colour that already reads is returned untouched, so an
/// uncoloured row looks exactly as before.
///
/// Written here rather than using `LinearRgba::ensure_contrast_ratio`, which
/// measures the wrong candidate on its "lighter" branch.
pub(crate) fn readable_on(color: LinearRgba, bg: LinearRgba, min_ratio: f32) -> LinearRgba {
    let opaque = LinearRgba(color.0, color.1, color.2, 1.);
    let bg = LinearRgba(bg.0, bg.1, bg.2, 1.);
    if contrast(opaque, bg) >= min_ratio {
        return color;
    }
    let target = if contrast(WHITE, bg) >= contrast(BLACK, bg) {
        WHITE
    } else {
        BLACK
    };
    const STEPS: usize = 20;
    for step in 1..=STEPS {
        let t = step as f32 / STEPS as f32;
        let mixed = LinearRgba(
            opaque.0 + (target.0 - opaque.0) * t,
            opaque.1 + (target.1 - opaque.1) * t,
            opaque.2 + (target.2 - opaque.2) * t,
            1.,
        );
        if contrast(mixed, bg) >= min_ratio {
            return LinearRgba(mixed.0, mixed.1, mixed.2, color.3);
        }
    }
    LinearRgba(target.0, target.1, target.2, color.3)
}

/// Text colour for a row filled with `bg` when the user picked none: the
/// theme's `fg` while it reads, else whichever of near-white and near-black
/// reads better.
pub(crate) fn auto_text(bg: LinearRgba, fg: LinearRgba) -> LinearRgba {
    const MIN: f32 = 4.5;
    if contrast(fg, bg) >= MIN {
        return fg;
    }
    let light = LinearRgba(0.92, 0.92, 0.93, 1.);
    let dark = LinearRgba(0.012, 0.012, 0.014, 1.);
    if contrast(light, bg) >= contrast(dark, bg) {
        light
    } else {
        dark
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colors(bg: &str) -> TabColors {
        TabColors {
            bg: Some(bg.into()),
            fg: None,
        }
    }

    #[test]
    fn parses_hex_and_refuses_the_rest() {
        assert!(parse_hex("#336699").is_some());
        assert!(parse_hex(" #fff ").is_some());
        assert_eq!(parse_hex("#fff"), parse_hex("#ffffff"));
        assert!(parse_hex("336699").is_none());
        assert!(parse_hex("#33669").is_none());
        assert!(parse_hex("#zzzzzz").is_none());
        assert!(parse_hex("#é12").is_none());
    }

    #[test]
    fn a_tabs_own_colour_beats_its_group() {
        let own = colors("#ff0000");
        let row = effective(Some(&own), Some("#0000ff"));
        assert_eq!(row.bg, parse_hex("#ff0000"));
        let row = effective(None, Some("#0000ff"));
        assert_eq!(row.bg, parse_hex("#0000ff"));
        let text_only = TabColors {
            bg: None,
            fg: Some("#000000".into()),
        };
        let row = effective(Some(&text_only), Some("#0000ff"));
        assert_eq!(row.bg, parse_hex("#0000ff"));
        assert_eq!(row.fg, parse_hex("#000000"));
        assert_eq!(effective(None, None).bg, None);
    }

    #[test]
    fn readable_on_reaches_the_ratio_on_any_background() {
        let amber = parse_hex("#f0b842").unwrap();
        for bg in [
            "#ffffff", "#f2d06b", "#808080", "#2a4d8f", "#000000", "#f0b842",
        ] {
            let bg = parse_hex(bg).unwrap();
            let out = readable_on(amber, bg, 3.0);
            assert!(contrast(out, bg) >= 3.0, "bg {bg:?} -> {out:?}");
        }
    }

    #[test]
    fn readable_on_leaves_a_readable_colour_alone() {
        let amber = parse_hex("#f0b842").unwrap();
        let dark = parse_hex("#101010").unwrap();
        assert_eq!(readable_on(amber, dark, 3.0), amber);
        let faded = LinearRgba(0.1, 0.1, 0.1, 0.5);
        let out = readable_on(faded, dark, 3.0);
        assert_eq!(out.3, 0.5);
    }

    #[test]
    fn auto_text_picks_what_reads() {
        let theme_fg = parse_hex("#e6e6e6").unwrap();
        let yellow = parse_hex("#f2d06b").unwrap();
        let navy = parse_hex("#1a2a4a").unwrap();
        assert!(contrast(auto_text(yellow, theme_fg), yellow) >= 4.5);
        assert_eq!(auto_text(navy, theme_fg), theme_fg);
    }

    #[test]
    fn a_folder_colour_is_taken_back_once_on_first_sight() {
        let mut store = TabColorStore::default();
        assert!(store.set(1, Some("/src/a"), colors("#ff0000")));
        assert!(!store.set(1, Some("/src/a"), colors("#ff0000")));
        // A new tab in the same folder picks it up.
        store.adopt(2, Some("/src/a"));
        assert_eq!(store.get(2), Some(&colors("#ff0000")));
        // A tab with no folder yet waits.
        store.adopt(3, None);
        assert!(store.needs_dir(3));
        store.adopt(3, Some("/src/b"));
        assert!(!store.needs_dir(3));
        assert_eq!(store.get(3), None);
        // Later it never adopts again, even in a coloured folder.
        store.adopt(3, Some("/src/a"));
        assert_eq!(store.get(3), None);
    }

    #[test]
    fn clearing_forgets_the_folder_and_prune_drops_dead_tabs() {
        let mut store = TabColorStore::default();
        store.set(1, Some("/src/a"), colors("#ff0000"));
        assert!(store.set(1, Some("/src/a"), TabColors::default()));
        assert!(store.by_dir().is_empty());
        assert_eq!(store.get(1), None);
        store.set(2, None, colors("#ff0000"));
        store.prune(&[]);
        assert_eq!(store.get(2), None);
    }

    #[test]
    fn the_folder_map_is_bounded() {
        let mut store = TabColorStore::default();
        for i in 0..(MAX_DIRS + 10) {
            store.set(i as TabId, Some(&format!("/d/{i}")), colors("#ff0000"));
        }
        assert_eq!(store.by_dir().len(), MAX_DIRS);
        assert!(store.by_dir().contains_key(&format!("/d/{}", MAX_DIRS + 9)));
    }
}
