# Photon Painter Shared Widget & API Map

Quick lookup of real shared APIs in `crates/ui-kit` (`L4`) and `crates/ui-iced-kit` (`L5`).
Check this table before instantiating any raw `iced::widget::*` in `L6` (`ui-iced-painter`).

## Theme, Typography & Icons
| Need | Crate | Symbol |
| :--- | :--- | :--- |
| Design tokens (Dark/Light/HighContrast) | `engine-ui` (`L1`) | `DesignTokens::from_mode(...)` |
| Iced theme styles (button, pick_list, input, panel, dialog, divider, popup) | `ui-iced-kit` (`L5`) | `ThemeTokens` (`crates/ui-iced-kit/src/theme.rs`) |
| Embedded UI fonts (`0 ms` scan) | `ui-iced-kit` (`L5`) | `BUNDLED_UI_FONTS`, `DEFAULT_FONT`, `ui_font(UiFontFamily)` |
| Vector icon widget (`4×4` SSAA) | `ui-iced-kit` (`L5`) | `pill::vector_icon_widget(IconId, px, color)` |
| Icon button | `ui-iced-kit` (`L5`) | `pill::action_icon_button(...)` |
| Overlay-safe tooltip | `ui-iced-kit` (`L5`) | `overlay_tooltip::overlay_safe_tooltip(...)` |
| Desktop DPI / Wayland CSD | `ui-kit` (`L4`) / `ui-iced-kit` (`L5`) | `desktop::resolve_ui_scale`, `titlebar::window_titlebar`, `titlebar::wrap_with_window_chrome` |

## Shell Chrome (`studio` & `layers_panel`)
| Surface | Symbol |
| :--- | :--- |
| Top MenuBar & dropdown | `studio::themed_menubar`, `studio::menubar_dropdown_overlay` |
| Options Toolbar (Pattern A) | `studio::themed_options_bar`, `studio::themed_options_bar_with_tooltips` |
| ToolRail + sub-tool flyout | `studio::themed_tool_rail`, `tool_flyout_overlay` |
| Document Tab Bar + context menu | `studio::themed_document_tab_bar_with_tooltips`, `studio::tab_context_menu_overlay` |
| Canvas / context menu | `studio::context_menu_overlay`, `menu::build_canvas_context_menu` |
| Right Sidebar (docked + floating) | `studio::themed_right_sidebar_with_thumbs`, `floating_sidebar::right_sidebar_overlay` |
| Layers / Channels / Paths / History / Swatches / Arrange | `layers_panel`, `sidebar_panels`, `arrange_panel` |
| Home / Splash screen | `studio::splash_workspace_screen` |
| Crash-recovery banner | `kit::recovery_banner` |

## Dialogs, Overlays & Popovers
| Pattern | Symbol |
| :--- | :--- |
| Modal Form / Vertical-Tab Dialog (Pattern B) | `kit::dialog_model_overlay` (`DialogTabPlacement::Left` + `preferred_width`) |
| Floating non-modal panel (`Refine Edge`, `Color Range`) | `kit::dialog_model_panel` |
| [WidgetCard settings group](../../../../docs/UI_GUIDELINES.md#24-widgetcard) | L5 composition pattern. Use a padded header, `kit::divider(tokens)` and a padded form body inside one token-styled container. |
| Low-level modal / floating card frame | `kit::modal_overlay`, `kit::centered_modal_overlay`, `kit::floating_card_layer` |
| Vertical tab rail / compact dropdown | `kit::dialog_navigation` (internal to `kit.rs`) |
| New Document dialog (Pattern D) | `new_document::new_document_dialog_overlay`, `new_document::new_document_dialog_card` |
| 5-Region Studio Dialog (Pattern E: Liquify, Camera Raw, AI tools) | `canvas_studio_dialog::canvas_studio_dialog_overlay`, `studio_compact_button`, `StudioDialogSlots`, `StudioDialogEvent` |
| Levels / Curves dialogs (Pattern C) | `tone_dialogs::levels_dialog_card`, `tone_dialogs::curves_dialog_card`, `tone_dialogs::floating_tone_dialog_overlay` |
| Color Picker | `color_picker` (`crates/ui-iced-kit/src/color_picker/`) |
| Gradient Editor / Popover / Swatch | `gradient_editor::gradient_editor_dialog_card`, `gradient_popover::gradient_popover_content`, `gradient_swatch::gradient_swatch_widget` |
| Brush Settings (`F5`) / Panel / Popover | `brush_settings::brush_settings_panel_body`, `brush_panel::floating_brush_panel_overlay`, `brush_popover::brush_popover_content` |
| Inline & Full Text Editor | `inline_text::inline_text_editor_card`, `inline_text::full_text_editor_dialog` |
| Popup Palette | `popup_palette::popup_palette_overlay` |
| Toolbar Popover | `toolbar_popover::toolbar_popover_overlay`, `toolbar_popover::PopoverTriggerWidget` |

## Functional Controls & Stage
| Control | Symbol |
| :--- | :--- |
| Compact numeric scrubber (`82–96 px` toolbar, `Fill` panel) | `scrubber::CompactScrubber` |
| Toggle pill (`34×18 px`), divider, segmented group, anchor grid | `kit::toggle_control`, `kit::divider`, `kit::segmented_group`, `kit::anchor_grid` |
| Live histogram widget | `studio_histogram::studio_histogram_widget` |
| Curves / Levels graph widget | `tone_graph::curves_graph_widget`, `tone_graph::levels_graph_widget` |
| GPU Canvas Stage & tiles | `image_stage::ImageStage`, `image_stage::InteractiveImageStage`, `canvas_gpu::TilePyramid`, `canvas_gpu::SparseTileOverlay` |
| Text truncation helpers (`L4`) | `studio::truncate_filename_preserving_ext`, `studio::truncate_path_middle` |
| Menu width estimation (`L4`) | `menu_bar::estimate_menu_text_width`, `menu::compute_context_entries_width` |
| Screenshot capture (`L5`) | `capture_window_screenshot_task` |
