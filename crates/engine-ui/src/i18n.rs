//! Zero-IO static internationalization (`L1`, zero GUI) shared across Core, CLI, and all UI shells.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Supported UI & engine message locales.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Locale {
    #[default]
    En,
    Vi,
}

impl Locale {
    pub const ALL: &'static [Self] = &[Self::En, Self::Vi];

    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Vi => "vi",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Vi => "Tiếng Việt",
        }
    }
}

/// Extensible static-first translation catalog owned by `UiState`.
///
/// Built-in core strings (`ui.*`) are embedded with zero disk I/O; feature modules
/// (`engine-viewer`, future `engine-editor`) register their domain entries on install.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct I18nCatalog {
    entries: BTreeMap<String, BTreeMap<Locale, String>>,
}

impl Default for I18nCatalog {
    fn default() -> Self {
        let mut cat = Self { entries: BTreeMap::new() };
        cat.insert_batch(CORE_TRANSLATIONS);
        cat
    }
}

impl I18nCatalog {
    /// Registers `(key, en, vi)` translation tuples from a module.
    pub fn insert_batch(&mut self, rows: &[(&str, &str, &str)]) {
        for &(key, en, vi) in rows {
            let mut map = BTreeMap::new();
            map.insert(Locale::En, en.to_string());
            map.insert(Locale::Vi, vi.to_string());
            self.entries.insert(key.to_string(), map);
        }
    }

    /// Resolves a key for `locale`, falling back to `En`, then returning `key_or_fallback` verbatim.
    pub fn tr(&self, locale: Locale, key_or_fallback: &str) -> String {
        if let Some(map) = self.entries.get(key_or_fallback)
            && let Some(val) = map.get(&locale).or_else(|| map.get(&Locale::En))
        {
            return val.clone();
        }
        key_or_fallback.to_string()
    }

    /// Lists all keys currently registered in the catalog.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    /// Looks up an exact translation without fallback (useful for parity tests).
    pub fn get(&self, locale: Locale, key: &str) -> Option<&str> {
        self.entries.get(key).and_then(|m| m.get(&locale)).map(String::as_str)
    }
}

const CORE_TRANSLATIONS: &[(&str, &str, &str)] = &[
    ("ui.nav.home", "Home", "Trang chủ"),
    ("ui.nav.commands", "Commands", "Lệnh"),
    ("ui.theme.system", "System", "Theo hệ thống"),
    ("ui.theme.dark", "Dark", "Tối"),
    ("ui.theme.light", "Light", "Sáng"),
    ("ui.theme.high_contrast", "High Contrast", "Tương phản cao"),
    ("ui.locale.en", "English", "Tiếng Việt -> EN"),
    ("ui.locale.vi", "Tiếng Việt", "Tiếng Việt"),
    ("ui.history.undo", "Undo", "Hoàn tác"),
    ("ui.history.redo", "Redo", "Làm lại"),
    ("ui.dialog.open_setting", "Settings", "Cài đặt"),
    ("ui.dialog.open_setting.title", "Settings", "Cài đặt"),
    ("ui.window.open_mirror", "New Sync Window", "Cửa sổ đồng bộ mới"),
    ("ui.debug.toggle", "Debug Log", "Nhật ký Debug"),
    ("ui.button.confirm", "Confirm", "Xác nhận"),
    ("ui.button.ok", "OK", "OK"),
    ("ui.button.save", "Save & Close", "Lưu & Đóng"),
    ("ui.button.apply", "Apply", "Áp dụng"),
    ("ui.button.reset", "Reset", "Đặt lại"),
    ("ui.button.live_preview", "Live Preview", "Xem trước"),
    ("ui.button.cancel", "Cancel", "Huỷ"),
    ("ui.button.close", "Close", "Đóng"),
    ("ui.error.prefix", "Error", "Lỗi"),
    ("ui.settings.title", "Settings", "Cài đặt"),
    ("ui.settings.tab.general", "General", "Chung"),
    ("ui.settings.tab.appearance", "Appearance", "Giao diện"),
    ("ui.settings.tab.ocr_translate", "OCR & Translate", "OCR & Dịch"),
    ("ui.settings.tab.debug", "Debug", "Debug"),
    ("ui.settings.ocr.enable", "Enable OCR & Translate", "Bật OCR & Dịch ảnh"),
    ("ui.settings.ocr.engine", "Default OCR Engine", "Bộ OCR mặc định"),
    ("ui.settings.ocr.engine.tesseract", "Tesseract", "Tesseract"),
    ("ui.settings.ocr.engine.manga_ocr", "Manga-OCR (JP)", "Manga-OCR (JP)"),
    ("ui.settings.ocr.engine.rapidocr", "RapidOCR", "RapidOCR"),
    ("ui.settings.ocr.source_lang", "Source Language", "Ngôn ngữ nguồn"),
    ("ui.settings.ocr.target_lang", "Target Language", "Ngôn ngữ đích"),
    ("ui.settings.ocr.lang.eng", "English", "Tiếng Anh"),
    ("ui.settings.ocr.lang.jpn", "Japanese", "Tiếng Nhật"),
    ("ui.settings.ocr.lang.jpn_vert", "Japanese (Vertical)", "Tiếng Nhật (Dọc)"),
    ("ui.settings.ocr.lang.vie", "Vietnamese", "Tiếng Việt"),
    ("ui.settings.ocr.lang.chi_sim", "Chinese", "Tiếng Trung"),
    ("ui.settings.ocr.lang.kor", "Korean", "Tiếng Hàn"),
    ("ui.settings.ocr.target.vi", "Vietnamese", "Tiếng Việt"),
    ("ui.settings.ocr.target.en", "English", "Tiếng Anh"),
    ("ui.settings.ocr.target.ja", "Japanese", "Tiếng Nhật"),
    ("ui.settings.ocr.target.zh-CN", "Chinese", "Tiếng Trung"),
    ("ui.settings.ocr.target.ko", "Korean", "Tiếng Hàn"),
    ("ui.settings.ocr.auto_unload", "AI Idle Unload (sec, 0=keep)", "Tự giải phóng AI (giây, 0=giữ)"),
    ("ui.settings.debug.ime_input", "IME Input Test", "Ô nhập kiểm tra IME"),
    ("ui.settings.font", "Font Family", "Phông chữ"),
    ("ui.settings.font.noto_sans", "Noto Sans", "Noto Sans"),
    ("ui.settings.font.adwaita_sans", "Adwaita Sans", "Adwaita Sans"),
    ("ui.settings.font.noto_serif", "Noto Serif", "Noto Serif"),
    ("ui.settings.font_size", "Font Size", "Cỡ chữ"),
    ("ui.settings.size.small", "Small (12 px)", "Nhỏ (12 px)"),
    ("ui.settings.size.medium", "Medium (13 px)", "Vừa (13 px)"),
    ("ui.settings.size.large", "Large (15 px)", "Lớn (15 px)"),
    ("ui.settings.icon_size", "Icon Size", "Cỡ biểu tượng"),
    ("ui.settings.icon_size.compact", "Compact (14 px)", "Gọn (14 px)"),
    ("ui.settings.icon_size.standard", "Standard (16 px)", "Chuẩn (16 px)"),
    ("ui.settings.icon_size.large", "Large (20 px)", "Lớn (20 px)"),
    ("ui.settings.ui_scale", "UI Scale", "Tỷ lệ giao diện"),
    ("ui.settings.scale.auto", "Auto (System)", "Tự động (Hệ thống)"),
    ("ui.settings.scale.85", "85%", "85%"),
    ("ui.settings.scale.100", "100%", "100%"),
    ("ui.settings.scale.125", "125%", "125%"),
    ("ui.settings.scale.150", "150%", "150%"),
    ("ui.settings.scale.175", "175%", "175%"),
    ("ui.settings.scale.200", "200%", "200%"),
    ("ui.settings.backend", "Renderer Backend", "Bộ kết xuất (Renderer)"),
    ("ui.settings.backend.egui_glow", "egui + glow", "egui + glow"),
    ("ui.settings.backend.iced_wgpu", "iced + wgpu", "iced + wgpu"),
    ("ui.settings.restart_label", "Activation", "Áp dụng thay đổi"),
    (
        "ui.settings.restart_note",
        "Restart Photon Image Viewer to apply renderer changes.",
        "Khởi động lại Photon Image Viewer để áp dụng thay đổi bộ kết xuất.",
    ),
    ("ui.settings.theme", "Theme", "Giao diện"),
    ("ui.settings.startup_fit", "Startup Window", "Cửa sổ khi mở"),
    ("ui.settings.startup_fit.auto_fit", "Auto Fit", "Tự vừa khung"),
    ("ui.settings.startup_fit.fixed_size", "Fixed Size", "Kích thước cố định"),
    ("ui.settings.startup_fit.maximized", "Maximized", "Phóng to tối đa"),
    ("ui.settings.locale", "Language", "Ngôn ngữ"),
    ("ui.settings.locale.en", "English", "Tiếng Anh"),
    ("ui.settings.locale.vi", "Vietnamese (Tiếng Việt)", "Tiếng Việt"),
    ("ui.settings.auto_hide_toolbar", "Auto-hide Toolbars", "Tự ẩn thanh công cụ"),
    ("ui.settings.show_viewer_controls", "Show Viewer Controls (Edge Nav)", "Hiện nút điều hướng cạnh"),
    ("ui.settings.show_status_bar", "Show Status Bar", "Hiện thanh trạng thái"),
    ("ui.settings.external_editor", "External Editor", "Phần mềm chỉnh sửa"),
    ("ui.settings.external_editor.browse_title", "Select External Editor", "Chọn phần mềm chỉnh sửa"),
    ("ui.settings.anti_aliasing", "Anti-Aliasing", "Khử răng cưa"),
    ("ui.settings.preview_filter", "Preview & Zoom Filter", "Bộ lọc xem & thu phóng"),
    ("ui.settings.preview_filter.auto", "Auto", "Tự động"),
    ("ui.settings.preview_filter.bilinear", "Bilinear (Smooth)", "Song tuyến (Mượt)"),
    ("ui.settings.preview_filter.nearest", "Nearest (Crisp)", "Gần nhất (Sắc nét)"),
    ("ui.settings.preview_filter.sharp_bilinear", "Sharp Bilinear (Pixel)", "Song tuyến sắc (Pixel)"),
    ("ui.settings.preview_filter.bicubic", "Bicubic (Catmull-Rom)", "Song lập phương (Catmull-Rom)"),
    ("ui.settings.preview_filter.lanczos3", "Lanczos3 (Sharp)", "Lanczos3 (Sắc nét)"),
    ("ui.settings.krita_canvas_mode", "Krita Canvas Controls", "Điều khiển Canvas kiểu Krita"),
    ("ui.settings.canvas_control_scheme", "Canvas Controls", "Điều khiển Canvas"),
    ("ui.settings.canvas_scheme.photoshop", "Photoshop", "Photoshop"),
    ("ui.settings.canvas_scheme.krita", "Krita", "Krita"),
    ("ui.settings.canvas_scheme.hybrid", "Hybrid", "Hoà trộn"),
    ("ui.settings.saved", "Settings saved.", "Đã lưu cài đặt."),
    (
        "ui.settings.saved_restart",
        "Settings saved. Restart Photon Image Viewer to apply changes.",
        "Đã lưu cài đặt. Khởi động lại Photon Image Viewer để áp dụng thay đổi.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_translations_have_complete_non_empty_en_and_vi_parity() {
        let cat = I18nCatalog::default();
        for key in cat.keys() {
            for &loc in Locale::ALL {
                let text = cat.get(loc, key);
                assert!(text.is_some_and(|s| !s.trim().is_empty()), "missing `{key}` for {loc:?}");
            }
        }
    }
}
