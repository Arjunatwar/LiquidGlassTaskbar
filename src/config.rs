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

    pub fn short_label(&self) -> &'static str {
        match self {
            GlassMaterial::Crystal => "Crystal",
            GlassMaterial::Frosted => "Frosted",
            GlassMaterial::Obsidian => "Obsidian",
            GlassMaterial::Aurora => "Aurora",
        }
    }

    /// Returns base ARGB tint for GDI+ glass fill and ABGR tint for DWM ACCENT_POLICY.
    pub fn glass_colors(&self) -> GlassPalette {
        self.glass_palette(0.80, 0.88)
    }

    /// Returns dynamically scaled see-through Liquid Glass palette driven by user translucency
    /// and edge rim shine settings (supports standard GDI+, HQ SDF, and DWM Acrylic/Blur).
    pub fn glass_palette(&self, see_through: f32, rim_glow: f32) -> GlassPalette {
        let see = see_through.clamp(0.25, 0.96);
        let fill_mul = (1.14 - see * 0.98).clamp(0.08, 0.92);
        let rim_mul = (0.22 + rim_glow.clamp(0.0, 1.0) * 0.90).clamp(0.15, 1.15);

        let scale_a = |col: u32, mul: f32, min_a: u32, max_a: u32| -> u32 {
            let a = (((col >> 24) as f32 * mul).round() as u32).clamp(min_a, max_a);
            (a << 24) | (col & 0x00FF_FFFF)
        };

        let base = match self {
            GlassMaterial::Crystal => GlassPalette {
                dwm_abgr: 0x18_24_1E_18,
                fill_top: 0x36_FF_FF_FF,
                fill_bottom: 0x16_E8_F4_FF,
                sheen_top: 0x32_FF_FF_FF,
                rim_top: 0xCC_FF_FF_FF,
                rim_mid: 0x4E_E8_F6_FF,
                rim_bottom: 0x86_FF_FF_FF,
                inner_dark: 0x22_00_00_00,
                accent: 0xFF_64_D2_FF,
                text_primary: 0xFF_FF_FF_FF,
                text_secondary: 0xCC_E8_EE_F8,
            },
            GlassMaterial::Frosted => GlassPalette {
                dwm_abgr: 0x36_2E_28_24,
                fill_top: 0x48_FF_FF_FF,
                fill_bottom: 0x24_D8_E6_FA,
                sheen_top: 0x3C_FF_FF_FF,
                rim_top: 0xCE_FF_FF_FF,
                rim_mid: 0x58_FF_FF_FF,
                rim_bottom: 0x8A_EC_F4_FF,
                inner_dark: 0x26_00_00_00,
                accent: 0xFF_4F_B8_FF,
                text_primary: 0xFF_FF_FF_FF,
                text_secondary: 0xD4_EE_F4_FF,
            },
            GlassMaterial::Obsidian => GlassPalette {
                dwm_abgr: 0x62_18_14_12,
                fill_top: 0x28_FF_FF_FF,
                fill_bottom: 0x36_0A_0C_12,
                sheen_top: 0x22_FF_FF_FF,
                rim_top: 0xA4_FF_FF_FF,
                rim_mid: 0x34_B0_C4_DE,
                rim_bottom: 0x5E_D8_E6_FF,
                inner_dark: 0x3E_00_00_00,
                accent: 0xFF_7A_A2_F7,
                text_primary: 0xFF_F8_FA_FC,
                text_secondary: 0xC8_CB_D5_E1,
            },
            GlassMaterial::Aurora => GlassPalette {
                dwm_abgr: 0x26_2C_1A_18,
                fill_top: 0x38_E8_F6_FF,
                fill_bottom: 0x20_F0_DC_FF,
                sheen_top: 0x34_FF_FF_FF,
                rim_top: 0xD2_C4_F5_FF,
                rim_mid: 0x5E_B8_D0_FF,
                rim_bottom: 0x8E_F0_C8_FF,
                inner_dark: 0x22_08_0A_18,
                accent: 0xFF_9B_8C_FF,
                text_primary: 0xFF_FF_FF_FF,
                text_secondary: 0xD6_E8_EA_FF,
            },
        };

        GlassPalette {
            // Keep DWM Acrylic alpha >= 2 so Windows 11 DWM compositor never blackens clear regions
            dwm_abgr: scale_a(base.dwm_abgr, fill_mul * 1.15, 2, 185),
            fill_top: scale_a(base.fill_top, fill_mul, 4, 210),
            fill_bottom: scale_a(base.fill_bottom, fill_mul, 2, 200),
            sheen_top: scale_a(base.sheen_top, rim_mul, 4, 150),
            rim_top: scale_a(base.rim_top, rim_mul, 24, 245),
            rim_mid: scale_a(base.rim_mid, rim_mul, 10, 160),
            rim_bottom: scale_a(base.rim_bottom, rim_mul, 16, 210),
            inner_dark: scale_a(base.inner_dark, (0.45 + rim_mul * 0.5).min(1.1), 8, 120),
            accent: base.accent,
            text_primary: base.text_primary,
            text_secondary: base.text_secondary,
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
pub enum GlassBlurMode {
    Acrylic,
    SoftBlur,
    PureClear,
}

#[allow(dead_code)]
impl GlassBlurMode {
    pub fn label(&self) -> &'static str {
        match self {
            GlassBlurMode::Acrylic => "Acrylic",
            GlassBlurMode::SoftBlur => "Light Blur",
            GlassBlurMode::PureClear => "Pure Clear",
        }
    }

    pub fn gpu_badge(&self) -> &'static str {
        match self {
            GlassBlurMode::Acrylic => "LOW GPU • ACRYLIC",
            GlassBlurMode::SoftBlur => "TINY GPU • BLUR",
            GlassBlurMode::PureClear => "0% GPU • PURE CLEAR",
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

fn default_blur_mode() -> GlassBlurMode {
    GlassBlurMode::Acrylic
}

fn default_see_through() -> f32 {
    0.80
}

fn default_rim_glow() -> f32 {
    0.88
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    pub style: TaskbarStyle,
    pub material: GlassMaterial,
    #[serde(default = "default_glass_quality")]
    pub glass_quality: GlassQuality,
    #[serde(default = "default_blur_mode")]
    pub glass_blur_mode: GlassBlurMode,
    #[serde(default = "default_see_through")]
    pub glass_see_through: f32, // 0.25 (tinted) .. 0.96 (ultra see-through crystal)
    #[serde(default = "default_rim_glow")]
    pub glass_rim_glow: f32, // 0.0 .. 1.0 (specular meniscus & prism rim intensity)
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
            glass_blur_mode: GlassBlurMode::Acrylic,
            glass_see_through: 0.80,
            glass_rim_glow: 0.88,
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
