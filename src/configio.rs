//! Shared config file handling: finding the config folder, safe writes with a `.bak`
//! backup, startup loading with fallbacks, and the small persisted UI settings file.
//!
//! Startup loads try, in order: the config file itself, its `.bak` backup (the previous
//! version, kept by every save), and the shipped copy in `config/defaults/`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::groups::ConfigError;

pub const DEFAULTS_DIR_NAME: &str = "defaults";
pub const SETTINGS_FILE_NAME: &str = "settings.json";

/// In the browser every file lives in the in-browser files (see `vfs.rs`): the config in
/// `/config`, seeded from the shipped `config` built into the app on the first start (and
/// its `defaults` refreshed on every start), and the app folders (`saves`, `exports`,
/// autosaves) next to it.
const CONFIG_ROOT: &str = "/config";

/// The shipped `config` folder, built into the app.
const SHIPPED: &[(&str, &str)] = &[
    ("reprgroups.json", include_str!("../config/reprgroups.json")),
    ("selectiongroups.json", include_str!("../config/selectiongroups.json")),
    ("defaults/reprgroups.json", include_str!("../config/defaults/reprgroups.json")),
    ("defaults/selectiongroups.json", include_str!("../config/defaults/selectiongroups.json")),
    ("themes/dark/theme.json", include_str!("../config/themes/dark/theme.json")),
    ("themes/light/theme.json", include_str!("../config/themes/light/theme.json")),
];

/// Copies the shipped config into the user's: files the user doesn't have yet, and always
/// the `defaults` folder (so updates bring new defaults). The user's own files are never
/// overwritten.
pub fn seed() {
    let to = Path::new(CONFIG_ROOT);
    for (file, text) in SHIPPED {
        let dst = to.join(file);
        let refresh = file.starts_with(DEFAULTS_DIR_NAME);
        if refresh && crate::vfs::read_to_string(&dst).is_ok_and(|t| t == *text) {
            continue;
        }
        if refresh || !crate::vfs::exists(&dst) {
            if let Some(dir) = dst.parent() {
                let _ = crate::vfs::create_dir_all(dir);
            }
            if let Err(e) = crate::vfs::write(&dst, text) {
                eprintln!("could not copy the shipped config to {}: {e}", dst.display());
            }
        }
    }
}

/// Folders a config file may be in, most preferred first.
pub fn candidate_dirs() -> Vec<PathBuf> {
    vec![PathBuf::from(CONFIG_ROOT)]
}

/// The config folder in use.
pub fn config_dir() -> PathBuf {
    PathBuf::from(CONFIG_ROOT)
}

/// A folder of the app such as `exports` or `saves`.
pub fn app_folder(name: &str) -> PathBuf {
    Path::new("/").join(name)
}

/// The shipped default copy of a config file.
pub fn defaults_path(file_name: &str) -> PathBuf {
    config_dir().join(DEFAULTS_DIR_NAME).join(file_name)
}

pub fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".bak");
    path.with_file_name(name)
}

/// Writes `contents` to `path`. The previous file, if any, is first copied to
/// `<path>.bak`, and the new contents go through a temporary file that is then renamed, so
/// a crash never leaves a half-written config.
pub fn write_with_backup(path: &Path, contents: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        crate::vfs::create_dir_all(dir)?;
    }
    if crate::vfs::is_file(&path) {
        crate::vfs::copy(path, backup_path(path))?;
    }
    let mut tmp_name = path.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(".tmp");
    let tmp = path.with_file_name(tmp_name);
    crate::vfs::write(&tmp, contents)?;
    crate::vfs::rename(&tmp, path)
}

/// Loads a config at startup with fallbacks. `path` is the config file (if it exists);
/// `parse` reads one file. On success returns the value, the file it came from and a
/// notice if a fallback was used. On failure returns every error that occurred.
pub fn load_with_fallback<T>(
    path: Option<PathBuf>,
    file_name: &str,
    parse: impl Fn(&Path) -> Result<T, ConfigError>,
) -> Result<(T, PathBuf, Option<String>), String> {
    let mut errors = Vec::new();
    let mut candidates = Vec::new();
    if let Some(path) = &path {
        candidates.push((path.clone(), None));
        candidates.push((backup_path(path), Some("its backup (.bak)")));
    }
    candidates.push((defaults_path(file_name), Some("the shipped defaults")));

    for (candidate, fallback) in candidates {
        if !crate::vfs::is_file(&candidate) {
            continue;
        }
        match parse(&candidate) {
            Ok(value) => {
                let notice = match (fallback, errors.is_empty()) {
                    (Some(which), false) => Some(format!(
                        "{} could not be loaded ({}), so {which} was used instead.",
                        file_name,
                        errors.join("; ")
                    )),
                    _ => None,
                };
                return Ok((value, candidate, notice));
            }
            Err(e) => errors.push(format!("{}: {e}", candidate.display())),
        }
    }
    Err(errors.join("; "))
}

/// UI preferences that persist between runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiSettings {
    /// Hide the Top/Jungle/Mid/ADC/Support selection filter buttons.
    pub hide_selection_presets: bool,
    /// Hide the preset representational group tiles Top (3) to 15.
    pub hide_rgroup_presets: bool,
    /// Tag new picks with the roles of the active role filters (Top, Jungle, ...).
    pub auto_tag_roles: bool,
    /// The champion search finds every champion, whatever the selection group filters
    /// let through (the "All" toggle in the search box). Without search text the
    /// filters apply as usual.
    pub search_ignores_filters: bool,
    /// Versus mode: the server (see `versus::server_origin`) and the display name.
    pub versus_server: String,
    pub versus_name: String,
    /// Panel sizes, set by dragging the splitters.
    pub layout: Layout,
    /// Champion tile size in pixels (the top bar slider).
    pub tile_size: u32,
    /// Folder name of the selected theme in `config/themes/`.
    pub theme: String,
    /// Panels the user has hidden.
    pub hidden: Hidden,
    /// Easter eggs on or off (see `easter.rs`).
    pub easter_eggs: bool,
    /// The smooth animation profile (on by default) or the low-spec one: the app as it was
    /// before animations were added (see the `.anim-smooth` rules in `style.css`).
    pub smooth_animations: bool,
    /// The graph runs top to bottom (true) or left to right (false).
    pub graph_vertical: bool,
    /// Left to right became the browser version's default after settings had already been
    /// saved with top to bottom: set once that switch was made (see `load`), so a later
    /// choice of top to bottom stays. Missing from a file means not yet (`false`), unlike
    /// a fresh start, which starts with it done (see `Default`).
    #[serde(default)]
    pub graph_left_to_right_default: bool,
    /// Graph zoom (Ctrl+wheel), 1 = 100%: top to bottom and left to right.
    pub graph_zoom_v: f64,
    pub graph_zoom_h: f64,
    /// Show the draft state when hovering a graph node.
    pub node_previews: bool,
    /// Show the browser's tooltips (with debug details) on graph nodes.
    pub node_tooltips: bool,
    /// Minutes between autosaves of changed tabs; 0 turns autosave off.
    pub autosave_minutes: u32,
    /// Panel buttons shown or hidden differently from their defaults (Button settings).
    pub buttons: crate::buttons::Overrides,
    /// The Share and Follow buttons were shown once for settings saved before they were
    /// shown by default (see `load`), so hiding them later stays. Missing from a file means
    /// not yet (`false`), unlike a fresh start (see `Default`).
    #[serde(default)]
    pub share_follow_shown: bool,
    /// Help has been opened once, so its button no longer glows.
    pub help_seen: bool,
}

/// Which panels are hidden (collapsed to a bar). The team panels hide as a pair.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hidden {
    pub teams: bool,
    pub pool: bool,
    pub groups: bool,
    pub tree: bool,
}

impl Default for UiSettings {
    fn default() -> Self {
        UiSettings {
            hide_selection_presets: false,
            hide_rgroup_presets: false,
            auto_tag_roles: false,
            search_ignores_filters: false,
            versus_server: crate::versus::DEFAULT_SERVER.to_string(),
            versus_name: String::new(),
            layout: Layout::default(),
            tile_size: TILE_DEFAULT,
            theme: crate::theme::DEFAULT_THEME.to_string(),
            hidden: Hidden::default(),
            easter_eggs: true,
            smooth_animations: true,
            graph_vertical: false,
            graph_left_to_right_default: true,
            graph_zoom_v: 1.0,
            graph_zoom_h: 1.0,
            node_previews: true,
            node_tooltips: false,
            autosave_minutes: 2,
            buttons: Default::default(),
            share_follow_shown: true,
            help_seen: false,
        }
    }
}

pub const TILE_MIN: u32 = 40;
pub const TILE_MAX: u32 = 128;
pub const TILE_DEFAULT: u32 = 76;
pub const ZOOM_MIN: f64 = 0.3;
pub const ZOOM_MAX: f64 = 2.0;

/// Sizes of the resizable panels. Both side panels share one width in pixels (they resize
/// as a mirrored pair); the champion pool and the groups area are shares of the middle
/// column's height, and the graph gets the rest.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    /// Width of each side panel.
    pub side: f32,
    pub pool: f32,
    pub groups: f32,
    /// Left to right: the champion pool and groups area size themselves to the window
    /// (whole rows of tiles, see layout.rs) until the user drags them.
    pub h_auto: bool,
    /// Fullscreen: share of the height for the champion pool and groups row.
    pub fs_top: f32,
    /// Fullscreen: width of the groups column, in pixels.
    pub fs_groups: f32,
    /// Top-to-bottom graph: width of each side panel.
    pub v_side: f32,
    /// Top-to-bottom graph: share of the height for the champion pool and groups row, once
    /// the user has dragged it (see `v_auto`).
    pub v_top: f32,
    /// Top-to-bottom graph: the champion pool and groups row sizes itself to the window
    /// (up to four whole rows of champion tiles, see layout.rs) until the user drags it.
    pub v_auto: bool,
    /// Top-to-bottom graph: width of the groups column, in pixels.
    pub v_groups: f32,
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            side: 250.0,
            pool: 0.5,
            groups: 0.2,
            h_auto: true,
            fs_top: 0.36,
            fs_groups: 280.0,
            v_side: 250.0,
            v_top: 0.64,
            v_auto: true,
            v_groups: 280.0,
        }
    }
}

impl Layout {
    pub const SIDE_MIN: f32 = 160.0;
    pub const SIDE_MAX: f32 = 560.0;

    /// Keeps values from a hand-edited settings file usable.
    pub fn clamped(self) -> Layout {
        let pool = self.pool.clamp(0.1, 0.85);
        Layout {
            side: self.side.clamp(Self::SIDE_MIN, Self::SIDE_MAX),
            pool,
            groups: self.groups.clamp(0.05, (0.95 - pool).max(0.05)),
            fs_top: self.fs_top.clamp(0.15, 0.8),
            h_auto: self.h_auto,
            fs_groups: self.fs_groups.clamp(Self::SIDE_MIN, Self::SIDE_MAX),
            v_side: self.v_side.clamp(Self::SIDE_MIN, Self::SIDE_MAX),
            v_top: self.v_top.clamp(0.15, 0.8),
            v_auto: self.v_auto,
            v_groups: self.v_groups.clamp(Self::SIDE_MIN, Self::SIDE_MAX),
        }
    }

    /// CSS variables for the app root. The top-to-bottom graph has its own side width.
    pub fn css(&self, vertical: bool) -> String {
        let side = if vertical { self.v_side } else { self.side };
        format!(
            "--side-w: {side}px; --pool-frac: {}; --groups-frac: {}; --fs-top: {}; --fs-groups-w: {}px; --v-top: {}; --v-groups-w: {}px;",
            self.pool, self.groups, self.fs_top, self.fs_groups, self.v_top, self.v_groups
        )
    }
}

impl UiSettings {
    /// Loads `config/settings.json`; a missing or unreadable file gives the defaults.
    pub fn load() -> Self {
        let mut settings: UiSettings =
            crate::vfs::read_to_string(config_dir().join(SETTINGS_FILE_NAME))
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default();
        if !settings.share_follow_shown {
            for b in [crate::buttons::Button::Share, crate::buttons::Button::Follow] {
                crate::buttons::set_shown(&mut settings.buttons, b, true);
            }
            settings.share_follow_shown = true;
        }
        if !settings.graph_left_to_right_default {
            settings.graph_vertical = false;
            settings.graph_left_to_right_default = true;
        }
        if settings.versus_server.trim_end_matches('/') == crate::versus::DESKTOP_SERVER {
            settings.versus_server = crate::versus::DEFAULT_SERVER.to_string();
        }
        settings.layout = settings.layout.clamped();
        settings.tile_size = settings.tile_size.clamp(TILE_MIN, TILE_MAX);
        settings.graph_zoom_v = settings.graph_zoom_v.clamp(ZOOM_MIN, ZOOM_MAX);
        settings.graph_zoom_h = settings.graph_zoom_h.clamp(ZOOM_MIN, ZOOM_MAX);
        settings
    }

    pub fn save(&self) -> std::io::Result<()> {
        let dir = config_dir();
        crate::vfs::create_dir_all(&dir)?;
        let text = serde_json::to_string_pretty(self).expect("settings serialize");
        crate::vfs::write(dir.join(SETTINGS_FILE_NAME), text + "\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("draftree-test-{name}-{}", std::process::id()));
        let _ = crate::vfs::remove_dir_all(&dir);
        crate::vfs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn writes_keep_a_backup() {
        let dir = scratch_dir("backup");
        let path = dir.join("x.json");
        write_with_backup(&path, "one").unwrap();
        assert!(!crate::vfs::exists(&backup_path(&path)));
        write_with_backup(&path, "two").unwrap();
        assert_eq!(crate::vfs::read_to_string(&path).unwrap(), "two");
        assert_eq!(crate::vfs::read_to_string(backup_path(&path)).unwrap(), "one");
        let _ = crate::vfs::remove_dir_all(dir);
    }

    #[test]
    fn falls_back_to_the_backup() {
        let dir = scratch_dir("fallback");
        let path = dir.join("x.json");
        crate::vfs::write(&path, "broken").unwrap();
        crate::vfs::write(backup_path(&path), "good").unwrap();
        let parse = |p: &Path| {
            let text = crate::vfs::read_to_string(p).unwrap();
            if text == "good" {
                Ok(text)
            } else {
                Err(ConfigError("bad".into()))
            }
        };
        let (value, from, notice) =
            load_with_fallback(Some(path.clone()), "no-such-default.json", parse).unwrap();
        assert_eq!(value, "good");
        assert_eq!(from, backup_path(&path));
        assert!(notice.unwrap().contains("backup"));
        let _ = crate::vfs::remove_dir_all(dir);
    }

    #[test]
    fn settings_round_trip() {
        let s = UiSettings {
            hide_selection_presets: true,
            hide_rgroup_presets: false,
            auto_tag_roles: true,
            search_ignores_filters: true,
            versus_server: "https://example.com".into(),
            versus_name: "Alice".into(),
            layout: Layout {
                side: 300.0,
                ..Layout::default()
            },
            tile_size: 90,
            theme: "light".into(),
            hidden: Hidden {
                teams: true,
                tree: true,
                ..Hidden::default()
            },
            easter_eggs: false,
            smooth_animations: false,
            graph_vertical: false,
            graph_left_to_right_default: true,
            graph_zoom_v: 1.5,
            graph_zoom_h: 0.5,
            node_previews: false,
            node_tooltips: true,
            autosave_minutes: 5,
            buttons: [("merge".to_string(), true), ("save".to_string(), false)].into(),
            share_follow_shown: true,
            help_seen: true,
        };
        let text = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<UiSettings>(&text).unwrap(), s);
        // Missing fields fall back to defaults.
        assert_eq!(
            serde_json::from_str::<UiSettings>("{}").unwrap(),
            UiSettings::default()
        );
        // Settings files from before the layout was saved still load.
        let old: UiSettings = serde_json::from_str(r#"{"hide_rgroup_presets": true}"#).unwrap();
        assert!(old.hide_rgroup_presets);
        assert_eq!(old.layout, Layout::default());
        // Settings from before Button settings: default buttons, and Help glows once.
        assert!(old.buttons.is_empty() && !old.help_seen);
        assert_eq!(old.tile_size, TILE_DEFAULT);
        assert_eq!(old.hidden, Hidden::default());
        assert!(old.easter_eggs, "easter eggs are on unless turned off");
        assert!(old.smooth_animations, "smooth animations unless turned off");
        assert!(
            old.graph_vertical,
            "the graph runs top to bottom unless changed"
        );
        assert_eq!((old.graph_zoom_v, old.graph_zoom_h), (1.0, 1.0));
        assert!(old.node_previews && !old.node_tooltips);
    }

    #[test]
    fn layout_is_clamped() {
        let wild = Layout {
            side: 5000.0,
            pool: 2.0,
            groups: 0.5,
            h_auto: false,
            fs_top: 3.0,
            fs_groups: 1.0,
            v_side: 1.0,
            v_top: 0.0,
            v_auto: false,
            v_groups: 9000.0,
        }
        .clamped();
        assert_eq!((wild.fs_top, wild.fs_groups), (0.8, Layout::SIDE_MIN));
        assert_eq!(
            (wild.v_side, wild.v_top, wild.v_groups),
            (Layout::SIDE_MIN, 0.15, Layout::SIDE_MAX)
        );
        assert_eq!(wild.side, Layout::SIDE_MAX);
        assert!(wild.pool + wild.groups <= 0.95 + f32::EPSILON);
    }

    #[test]
    fn seeding_copies_missing_files_and_refreshes_defaults() {
        let root = std::env::temp_dir().join(format!("recvrve-seed-{}", std::process::id()));
        let _ = crate::vfs::remove_dir_all(&root);
        let (from, to) = (root.join("shipped"), root.join("user"));
        crate::vfs::create_dir_all(from.join("defaults")).unwrap();
        crate::vfs::create_dir_all(from.join("themes/dark")).unwrap();
        crate::vfs::write(from.join("reprgroups.json"), "shipped").unwrap();
        crate::vfs::write(from.join("defaults/reprgroups.json"), "new default").unwrap();
        crate::vfs::write(from.join("themes/dark/theme.json"), "dark").unwrap();
        crate::vfs::create_dir_all(to.join("defaults")).unwrap();
        crate::vfs::write(to.join("reprgroups.json"), "mine").unwrap();
        crate::vfs::write(to.join("defaults/reprgroups.json"), "old default").unwrap();
        seed(&from, &to).unwrap();
        let read = |p: &str| crate::vfs::read_to_string(to.join(p)).unwrap();
        assert_eq!(read("reprgroups.json"), "mine");
        assert_eq!(read("defaults/reprgroups.json"), "new default");
        assert_eq!(read("themes/dark/theme.json"), "dark");
        // A missing source is fine.
        seed(&root.join("nothing"), &to).unwrap();
        let _ = crate::vfs::remove_dir_all(&root);
    }
}
