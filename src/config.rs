use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskbarStyle {
    Mac,
    Android,
    WindowsGlass,
    NativeGlass,
    Stock,
}

#[allow(dead_code)]
impl TaskbarStyle {
    pub fn label(&self) -> &'static str {
        match self {
            TaskbarStyle::Mac => "Mac Style",
            TaskbarStyle::Android => "Android Style",
            TaskbarStyle::WindowsGlass => "Windows Glass",
            TaskbarStyle::NativeGlass => "Native Glass",
            TaskbarStyle::Stock => "Stock Windows",
        }
    }

    pub fn is_custom_dock(&self) -> bool {
        matches!(
            self,
            TaskbarStyle::Mac | TaskbarStyle::Android | TaskbarStyle::WindowsGlass
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GlassMaterial {
    Crystal,
    Frosted,
    Obsidian,
    Aurora,
}

#[allow(dead_code)]
impl GlassMaterial {
    pub fn label(&self) -> &'static str {
        match self {
            GlassMaterial::Crystal => "Crystal Clear",
            GlassMaterial::Frosted => "Frosted Liquid",
            GlassMaterial::Obsidian => "Obsidian Glass",
            GlassMaterial::Aurora => "Aurora Prism",
        }
    }

    /// Returns ARGB tint for GDI+ glass fill and ABGR tint for DWM ACCENT_POLICY.
    pub fn glass_colors(&self) -> GlassPalette {
        match self {
            GlassMaterial::Crystal => GlassPalette {
                dwm_abgr: 0x16_22_1C_18,
                fill_top: 0x38_FF_FF_FF,
                fill_bottom: 0x1A_E8_F2_FF,
                sheen_top: 0x32_FF_FF_FF,
                rim_top: 0xBE_FF_FF_FF,
                rim_mid: 0x42_E6_F4_FF,
                rim_bottom: 0x7A_FF_FF_FF,
                inner_dark: 0x28_00_00_00,
                accent: 0xFF_64_D2_FF,
                text_primary: 0xFF_FF_FF_FF,
                text_secondary: 0xCC_E8_EE_F8,
            },
            GlassMaterial::Frosted => GlassPalette {
                dwm_abgr: 0x36_2E_28_24,
                fill_top: 0x48_FF_FF_FF,
                fill_bottom: 0x26_D8_E6_FA,
                sheen_top: 0x3E_FF_FF_FF,
                rim_top: 0xCC_FF_FF_FF,
                rim_mid: 0x55_FF_FF_FF,
                rim_bottom: 0x88_EC_F4_FF,
                inner_dark: 0x2E_00_00_00,
                accent: 0xFF_4F_B8_FF,
                text_primary: 0xFF_FF_FF_FF,
                text_secondary: 0xD4_EE_F4_FF,
            },
            GlassMaterial::Obsidian => GlassPalette {
                dwm_abgr: 0x66_18_14_12,
                fill_top: 0x26_FF_FF_FF,
                fill_bottom: 0x34_0A_0C_12,
                sheen_top: 0x22_FF_FF_FF,
                rim_top: 0x9C_FF_FF_FF,
                rim_mid: 0x30_B0_C4_DE,
                rim_bottom: 0x58_D8_E6_FF,
                inner_dark: 0x48_00_00_00,
                accent: 0xFF_7A_A2_F7,
                text_primary: 0xFF_F8_FA_FC,
                text_secondary: 0xC8_CB_D5_E1,
            },
            GlassMaterial::Aurora => GlassPalette {
                dwm_abgr: 0x28_2C_1A_18,
                fill_top: 0x3A_E8_F6_FF,
                fill_bottom: 0x24_F0_DC_FF,
                sheen_top: 0x36_FF_FF_FF,
                rim_top: 0xCE_C4_F5_FF,
                rim_mid: 0x5C_B8_D0_FF,
                rim_bottom: 0x8A_F0_C8_FF,
                inner_dark: 0x28_08_0A_18,
                accent: 0xFF_9B_8C_FF,
                text_primary: 0xFF_FF_FF_FF,
                text_secondary: 0xD6_E8_EA_FF,
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct GlassPalette {
    pub dwm_abgr: u32,
    pub fill_top: u32,
    pub fill_bottom: u32,
    pub sheen_top: u32,
    pub rim_top: u32,
    pub rim_mid: u32,
    pub rim_bottom: u32,
    pub inner_dark: u32,
    pub accent: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GlassQuality {
    Standard,
    High,
}

#[allow(dead_code)]
impl GlassQuality {
    pub fn is_high(&self) -> bool {
        matches!(self, GlassQuality::High)
    }

    pub fn label(&self) -> &'static str {
        match self {
            GlassQuality::Standard => "Standard",
            GlassQuality::High => "High Quality",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowAnimStyle {
    Genie,
    Scale,
    Off,
}

impl WindowAnimStyle {
    pub fn label(&self) -> &'static str {
        match self {
            WindowAnimStyle::Genie => "Genie",
            WindowAnimStyle::Scale => "Scale",
            WindowAnimStyle::Off => "Off",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DockSize {
    Compact,
    Balanced,
    Large,
}

impl DockSize {
    pub fn icon_px(&self) -> i32 {
        match self {
            DockSize::Compact => 36,
            DockSize::Balanced => 40,
            DockSize::Large => 46,
        }
    }

    pub fn bar_height(&self) -> i32 {
        match self {
            DockSize::Compact => 52,
            DockSize::Balanced => 58,
            DockSize::Large => 64,
        }
    }

    /// Fixed logical-dp bottom reservation zone so maximized windows never change size
    /// between styles, hover animations, or dock icon sizes.
    pub fn fixed_reserve_dp() -> f32 {
        74.0
    }

    pub fn label(&self) -> &'static str {
        match self {
            DockSize::Compact => "Compact",
            DockSize::Balanced => "Balanced",
            DockSize::Large => "Large",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedApp {
    pub id: String,
    pub name: String,
    pub target: String,
    pub is_aumid: bool,
}

fn default_true() -> bool {
    true
}

fn default_glass_quality() -> GlassQuality {
    GlassQuality::High
}

fn default_window_anim() -> WindowAnimStyle {
    WindowAnimStyle::Genie
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    pub style: TaskbarStyle,
    pub material: GlassMaterial,
    #[serde(default = "default_glass_quality")]
    pub glass_quality: GlassQuality,
    #[serde(default = "default_window_anim")]
    pub window_anim: WindowAnimStyle,
    pub dock_size: DockSize,
    pub magnification: f32, // 0.0 (off), 0.22 (subtle), 0.36 (mac pro)
    pub auto_hide_fullscreen: bool,
    pub auto_hide_always: bool,
    pub show_status_pill: bool,
    pub native_center_icons: bool,
    #[serde(default = "default_true")]
    pub avoid_window_overlap: bool,
    pub pinned_apps: Vec<PinnedApp>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            style: TaskbarStyle::Mac,
            material: GlassMaterial::Crystal,
            glass_quality: GlassQuality::High,
            window_anim: WindowAnimStyle::Genie,
            dock_size: DockSize::Balanced,
            magnification: 0.28,
            auto_hide_fullscreen: true,
            auto_hide_always: false,
            show_status_pill: true,
            native_center_icons: true,
            avoid_window_overlap: true,
            pinned_apps: Vec::new(),
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("LiquidGlassTaskbar").join("config.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<AppConfig>(&text) {
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(&path, json);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemSnapshot {
    pub original_taskbar_al: Option<u32>,
    pub original_autostart: bool,
    #[serde(default)]
    pub original_work_area: Option<[i32; 4]>,
}

impl SystemSnapshot {
    pub fn snapshot_path() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("LiquidGlassTaskbar").join("rollback_snapshot.json")
    }

    pub fn capture_if_missing() -> Self {
        let path = Self::snapshot_path();
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(mut snap) = serde_json::from_str::<SystemSnapshot>(&text) {
                if snap.original_work_area.is_none() {
                    snap.original_work_area = crate::win32::capture_work_area_rect();
                    if let Ok(json) = serde_json::to_string_pretty(&snap) {
                        let _ = fs::write(&path, json);
                    }
                }
                if let Some(wa) = snap.original_work_area {
                    crate::win32::seed_original_work_area(wa);
                }
                return snap;
            }
        }
        let work_area = crate::win32::capture_work_area_rect();
        if let Some(wa) = work_area {
            crate::win32::seed_original_work_area(wa);
        }
        let snap = Self {
            original_taskbar_al: crate::win32::get_registry_dword(
                "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced",
                "TaskbarAl",
            ),
            original_autostart: crate::win32::is_autostart_enabled(),
            original_work_area: work_area,
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&snap) {
            let _ = fs::write(&path, json);
        }
        snap
    }

    pub fn load_or_default() -> Self {
        let path = Self::snapshot_path();
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(snap) = serde_json::from_str::<SystemSnapshot>(&text) {
                return snap;
            }
        }
        Self {
            original_taskbar_al: Some(1),
            original_autostart: false,
            original_work_area: None,
        }
    }

    pub fn rollback_system(&self) {
        crate::win32::rollback_windows_settings(
            self.original_taskbar_al,
            self.original_autostart,
            self.original_work_area,
        );
    }
}
