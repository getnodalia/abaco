// SPDX-License-Identifier: MIT OR Apache-2.0
//! The preferences file: `settings.json` in `ABACO_CONFIG_DIR`, or in the platform's config
//! folder. A missing, unreadable or corrupt file gives the defaults; it never stops the app.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Most recent files remembered.
pub const MAX_RECENT: usize = 8;
/// Fewest recent files a person can ask to keep.
pub const MIN_RECENT_LIMIT: usize = 3;
/// Most recent files a person can ask to keep.
pub const MAX_RECENT_LIMIT: usize = 20;
/// Interface size bounds, in percent.
pub const MIN_SCALE: u16 = 80;
pub const MAX_SCALE: u16 = 160;
/// How small and how big the page of a document gets, in percent.
pub const MIN_ZOOM: u16 = 50;
pub const MAX_ZOOM: u16 = 200;
/// Largest settings file read, in bytes.
const MAX_BYTES: u64 = 256 * 1024;

/// Light, dark or whatever the desktop uses.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// The sections of the side panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SidePanel {
    /// What the document defines, and the selected calculation worked out.
    #[default]
    Variables,
    Units,
    Document,
}

/// Where the value of a formula goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResultPlace {
    #[default]
    Beside,
    Below,
}

impl ResultPlace {
    pub const ALL: [ResultPlace; 2] = [ResultPlace::Beside, ResultPlace::Below];
}

/// The room between the cells of a document.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CellSpacing {
    Tight,
    #[default]
    Normal,
    Airy,
}

impl CellSpacing {
    pub const ALL: [CellSpacing; 3] = [CellSpacing::Tight, CellSpacing::Normal, CellSpacing::Airy];
}

/// How heavy something is drawn: a curve, a marker.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Weight {
    Light,
    #[default]
    Normal,
    Heavy,
}

impl Weight {
    pub const ALL: [Weight; 3] = [Weight::Light, Weight::Normal, Weight::Heavy];
}

/// The colours the curves of a figure take in turn.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineColours {
    #[default]
    Suite,
    Safe,
    Greys,
}

impl LineColours {
    pub const ALL: [LineColours; 3] = [LineColours::Suite, LineColours::Safe, LineColours::Greys];
}

/// The colours of the heights of a surface or a heat map.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HeightColours {
    #[default]
    Suite,
    Viridis,
    BlueRed,
    Greys,
}

impl HeightColours {
    pub const ALL: [HeightColours; 4] = [
        HeightColours::Suite,
        HeightColours::Viridis,
        HeightColours::BlueRed,
        HeightColours::Greys,
    ];
}

/// A corner of a plot.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Corner {
    #[default]
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
}

impl Corner {
    pub const ALL: [Corner; 4] = [
        Corner::TopRight,
        Corner::TopLeft,
        Corner::BottomRight,
        Corner::BottomLeft,
    ];
}

/// The lines between the blocks of a diagram.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WireShape {
    #[default]
    Curved,
    Angled,
}

impl WireShape {
    pub const ALL: [WireShape; 2] = [WireShape::Curved, WireShape::Angled];
}

/// What is behind the blocks of a diagram.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CanvasGrid {
    #[default]
    Dots,
    Lines,
    Plain,
}

impl CanvasGrid {
    pub const ALL: [CanvasGrid; 3] = [CanvasGrid::Dots, CanvasGrid::Lines, CanvasGrid::Plain];
}

impl CellSpacing {
    /// Points between two cells.
    pub fn points(self) -> f32 {
        match self {
            CellSpacing::Tight => 3.0,
            CellSpacing::Normal => 8.0,
            CellSpacing::Airy => 18.0,
        }
    }
}

impl Weight {
    /// What the usual size is multiplied by.
    pub fn factor(self) -> f32 {
        match self {
            Weight::Light => 0.65,
            Weight::Normal => 1.0,
            Weight::Heavy => 1.7,
        }
    }
}

/// Text size bounds of code and formulas, in percent.
pub const MIN_TEXT: u16 = 80;
pub const MAX_TEXT: u16 = 200;

/// How documents, code, figures and diagrams are drawn. It changes no file and no result.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Drawing {
    /// The size of formulas and results, in percent.
    pub formula_size: u16,
    pub result_place: ResultPlace,
    pub cell_spacing: CellSpacing,
    /// The size of scripts, the command window and notebook code, in percent.
    pub code_size: u16,
    pub line_numbers: bool,
    pub coloured_code: bool,
    pub line_colours: LineColours,
    pub height_colours: HeightColours,
    pub trace_weight: Weight,
    pub marker_size: Weight,
    /// Draw the grid even when the script did not ask for it.
    pub always_grid: bool,
    pub legend: Corner,
    pub wires: WireShape,
    pub canvas_grid: CanvasGrid,
}

impl Default for Drawing {
    fn default() -> Drawing {
        Drawing {
            formula_size: 100,
            result_place: ResultPlace::Beside,
            cell_spacing: CellSpacing::Normal,
            code_size: 100,
            line_numbers: true,
            coloured_code: true,
            line_colours: LineColours::Suite,
            height_colours: HeightColours::Suite,
            trace_weight: Weight::Normal,
            marker_size: Weight::Normal,
            always_grid: false,
            legend: Corner::TopRight,
            wires: WireShape::Curved,
            canvas_grid: CanvasGrid::Dots,
        }
    }
}

/// What the window shows: the maths document, the script workspace, the block diagrams or the
/// Wolfram Language notebook.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Workspace {
    #[default]
    Document,
    Script,
    Blocks,
    Notebook,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub workspace: Workspace,
    /// Script workspace: the variable browser on the left.
    pub show_workspace_panel: bool,
    /// Script workspace: the figures on the right.
    pub show_figures_panel: bool,
    pub appearance: Appearance,
    pub high_contrast: bool,
    pub reduced_motion: bool,
    /// The size of the interface, in percent (80 to 160).
    pub ui_scale: u16,
    /// Open on Home; off goes straight to the last document or a blank one.
    pub start_on_home: bool,
    /// Show the loading banner while the app starts.
    pub loading_banner: bool,
    /// Seconds the banner stays at least; 0 closes it as soon as the app is ready.
    pub banner_stay: u64,
    /// How many recent files are remembered (3 to 20).
    pub recent_limit: usize,
    /// Home shows a picture of each recent file.
    pub recent_thumbnails: bool,
    /// Home lists the recent files as rows instead of pictures.
    pub recent_rows: bool,
    /// Linux only: use the desktop's own window buttons instead of NDL's.
    pub native_window_controls: bool,
    /// `auto`, `es` or `en`.
    pub language: String,
    /// Significant digits for a new document (1 to 17).
    pub significant_digits: usize,
    /// How big the page of a document is drawn, in percent.
    pub page_zoom: u16,
    pub show_navigator: bool,
    pub show_side_panel: bool,
    /// What the side panel shows. It has a name of its own: files from before the variables were
    /// there say "units" because it was the only thing to show first.
    #[serde(rename = "side_panel_shows")]
    pub side_panel: SidePanel,
    pub recent: Vec<PathBuf>,
    /// The first launch opens the sample; once it has been shown this is `true`.
    pub sample_shown: bool,
    /// The last document that was open, to come back to.
    pub last_file: Option<PathBuf>,
    /// Look for a new release a while after starting.
    pub check_updates: bool,
    pub drawing: Drawing,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            workspace: Workspace::Document,
            show_workspace_panel: true,
            show_figures_panel: true,
            appearance: Appearance::System,
            high_contrast: false,
            reduced_motion: false,
            ui_scale: 100,
            start_on_home: true,
            loading_banner: true,
            banner_stay: 0,
            recent_limit: MAX_RECENT,
            recent_thumbnails: true,
            recent_rows: false,
            native_window_controls: false,
            language: "auto".to_owned(),
            significant_digits: abaco_doc::DEFAULT_SIGNIFICANT_DIGITS,
            page_zoom: 100,
            show_navigator: true,
            show_side_panel: true,
            side_panel: SidePanel::Variables,
            recent: Vec::new(),
            sample_shown: false,
            last_file: None,
            check_updates: true,
            drawing: Drawing::default(),
        }
    }
}

impl Settings {
    /// Where the file lives, when there is a home to put it in.
    pub fn file() -> Option<PathBuf> {
        config_dir().map(|d| d.join("settings.json"))
    }

    /// Reads the settings, or the defaults when there are none or they cannot be read.
    pub fn load() -> Settings {
        Settings::file()
            .map(|p| Settings::load_from(&p))
            .unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> Settings {
        let Ok(meta) = std::fs::metadata(path) else {
            return Settings::default();
        };
        if meta.len() > MAX_BYTES {
            return Settings::default();
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            return Settings::default();
        };
        serde_json::from_str::<Settings>(&text)
            .map(Settings::sanitized)
            .unwrap_or_default()
    }

    /// Writes the file atomically (beside it, then renamed over it).
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }

    pub fn save(&self) -> std::io::Result<()> {
        match Settings::file() {
            Some(path) => self.save_to(&path),
            None => Ok(()),
        }
    }

    /// Puts every value back in its range: a hand-edited file may hold anything.
    pub fn sanitized(mut self) -> Settings {
        self.page_zoom = self.page_zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        if !(1..=17).contains(&self.significant_digits) {
            self.significant_digits = abaco_doc::DEFAULT_SIGNIFICANT_DIGITS;
        }
        let known = crate::i18n::Lang::ALL
            .iter()
            .any(|l| l.code() == self.language);
        if self.language != "auto" && !known {
            self.language = "auto".to_owned();
        }
        self.ui_scale = self.ui_scale.clamp(MIN_SCALE, MAX_SCALE);
        self.recent_limit = self.recent_limit.clamp(MIN_RECENT_LIMIT, MAX_RECENT_LIMIT);
        self.recent.truncate(self.recent_limit);
        for size in [&mut self.drawing.formula_size, &mut self.drawing.code_size] {
            *size = (*size).clamp(MIN_TEXT, MAX_TEXT);
        }
        self
    }

    /// Moves `path` to the front of the recent files.
    pub fn remember(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent
            .truncate(self.recent_limit.clamp(MIN_RECENT_LIMIT, MAX_RECENT_LIMIT));
        self.last_file = Some(path.to_path_buf());
    }

    /// Forgets a file that no longer opens.
    pub fn forget(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        if self.last_file.as_deref() == Some(path) {
            self.last_file = None;
        }
    }
}

fn config_dir() -> Option<PathBuf> {
    let env = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    if let Some(dir) = env("ABACO_CONFIG_DIR") {
        return Some(PathBuf::from(dir));
    }
    if cfg!(target_os = "windows") {
        return env("APPDATA").map(|d| PathBuf::from(d).join("Abaco"));
    }
    if cfg!(target_os = "macos") {
        return env("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/Abaco"));
    }
    env("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env("HOME").map(|h| PathBuf::from(h).join(".config")))
        .map(|d| d.join("abaco"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_round_trip_through_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/settings.json");
        let mut s = Settings {
            appearance: Appearance::Dark,
            ..Settings::default()
        };
        s.remember(Path::new("/tmp/a.aba"));
        s.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path), s);
    }

    #[test]
    fn home_and_the_banner_are_on_unless_switched_off() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.json");
        std::fs::write(&path, r#"{"appearance":"dark"}"#).unwrap();
        let s = Settings::load_from(&path);
        assert!(s.start_on_home && s.loading_banner, "old files get both");
        let off = Settings {
            start_on_home: false,
            loading_banner: false,
            banner_stay: 3,
            ..Settings::default()
        };
        off.save_to(&path).unwrap();
        let s = Settings::load_from(&path);
        assert!(!s.start_on_home && !s.loading_banner);
        assert_eq!(s.banner_stay, 3);
    }

    #[test]
    fn a_missing_or_corrupt_file_gives_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            Settings::load_from(&dir.path().join("none.json")),
            Settings::default()
        );
        let bad = dir.path().join("bad.json");
        std::fs::write(&bad, "{ not json").unwrap();
        assert_eq!(Settings::load_from(&bad), Settings::default());
    }

    #[test]
    fn drawing_choices_round_trip_and_sizes_are_put_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.json");
        let s = Settings {
            check_updates: false,
            drawing: Drawing {
                result_place: ResultPlace::Below,
                line_colours: LineColours::Safe,
                height_colours: HeightColours::BlueRed,
                legend: Corner::BottomLeft,
                wires: WireShape::Angled,
                ..Drawing::default()
            },
            ..Settings::default()
        };
        s.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path), s);
        std::fs::write(&path, r#"{"drawing":{"code_size":9,"formula_size":9000}}"#).unwrap();
        let s = Settings::load_from(&path);
        assert_eq!(
            (s.drawing.code_size, s.drawing.formula_size),
            (MIN_TEXT, MAX_TEXT)
        );
        assert!(s.drawing.line_numbers && s.check_updates);
    }

    #[test]
    fn unknown_fields_and_missing_fields_are_tolerated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.json");
        std::fs::write(&path, r#"{"appearance":"dark","future":1}"#).unwrap();
        let s = Settings::load_from(&path);
        assert_eq!(s.appearance, Appearance::Dark);
        assert_eq!(s.significant_digits, 6);
    }

    #[test]
    fn out_of_range_values_are_put_back() {
        let s = Settings {
            significant_digits: 99,
            language: "xx".into(),
            ..Settings::default()
        }
        .sanitized();
        assert_eq!(s.significant_digits, 6);
        assert_eq!(s.language, "auto");
    }

    #[test]
    fn recent_files_are_unique_newest_first_and_capped() {
        let mut s = Settings::default();
        for i in 0..20 {
            s.remember(Path::new(&format!("/tmp/{i}.aba")));
        }
        s.remember(Path::new("/tmp/5.aba"));
        assert_eq!(s.recent.len(), MAX_RECENT);
        assert_eq!(s.recent[0], Path::new("/tmp/5.aba"));
        assert_eq!(
            s.recent
                .iter()
                .filter(|p| *p == Path::new("/tmp/5.aba"))
                .count(),
            1
        );
        s.forget(Path::new("/tmp/5.aba"));
        assert!(s.last_file.is_none());
        assert!(!s.recent.contains(&PathBuf::from("/tmp/5.aba")));
    }

    #[test]
    fn size_and_recent_limit_are_clamped_and_old_files_keep_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.json");
        std::fs::write(&path, r#"{"ui_scale":900,"recent_limit":0}"#).unwrap();
        let s = Settings::load_from(&path);
        assert_eq!(s.ui_scale, MAX_SCALE);
        assert_eq!(s.recent_limit, MIN_RECENT_LIMIT);
        assert!(s.recent_thumbnails, "on unless the person turned it off");
        std::fs::write(&path, r#"{"significant_digits":6}"#).unwrap();
        let s = Settings::load_from(&path);
        assert_eq!((s.ui_scale, s.recent_limit), (100, MAX_RECENT));
        let mut s = Settings {
            recent_limit: 12,
            ..Settings::default()
        };
        for i in 0..30 {
            s.remember(Path::new(&format!("/d/{i}.aba")));
        }
        assert_eq!(s.recent.len(), 12);
    }
}
