//! Shared keyboard shortcut mapping (`L4`, zero GUI) synchronized across `ui-egui` and `ui-iced`.

/// Modifier flags normalized across GUI toolkits (`command` = Ctrl on Linux/Windows, Cmd on macOS).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShortcutModifiers {
    pub command: bool,
    pub shift: bool,
    pub alt: bool,
}

/// Logical key identifiers mapped identically from `egui::Key` and `iced::keyboard::Key`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutKey {
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Space,
    Delete,
    Escape,
    F1,
    F11,
    Plus,
    Equals,
    Minus,
    Comma,
    Slash,
    Question,
    Digit0,
    Digit1,
    Char(char),
}

/// Directional scroll / pagination key actions interpreted per active view mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavKeyAction {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
}

/// Viewer or chrome action triggered by a keyboard shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutAction {
    DismissOverlayOrFullscreen,
    Nav(NavKeyAction),
    Command { control_id: &'static str, command_id: &'static str },
}

/// Resolves a normalized `(key, modifiers)` pair into a shared viewer or chrome action.
pub fn resolve_viewer_shortcut(key: ShortcutKey, mods: ShortcutModifiers) -> Option<ShortcutAction> {
    if key == ShortcutKey::Escape && !mods.command && !mods.alt {
        return Some(ShortcutAction::DismissOverlayOrFullscreen);
    }

    if mods.alt {
        return None;
    }

    if mods.command {
        return match key {
            ShortcutKey::Char('z') if mods.shift => cmd("key.redo", "engine.history.redo"),
            ShortcutKey::Char('z') => cmd("key.undo", "engine.history.undo"),
            ShortcutKey::Char('y') if !mods.shift => cmd("key.redo", "engine.history.redo"),
            ShortcutKey::Char('o') if !mods.shift => cmd("key.open", "viewer.openRequest"),
            ShortcutKey::Char('e') if mods.shift => cmd("key.export", "viewer.export"),
            ShortcutKey::Char('p') if !mods.shift => cmd("key.print", "viewer.print"),
            ShortcutKey::Char('c') if mods.shift => cmd("key.copy_path", "viewer.copyPath"),
            ShortcutKey::Char('c') => cmd("key.copy_image", "viewer.copyImage"),
            ShortcutKey::Comma if !mods.shift => cmd("key.settings", "settings.open"),
            ShortcutKey::Plus | ShortcutKey::Equals => cmd("key.zoom_in", "viewer.zoom.in"),
            ShortcutKey::Minus => cmd("key.zoom_out", "viewer.zoom.out"),
            ShortcutKey::Digit1 => cmd("key.zoom_actual", "viewer.zoom.actual"),
            ShortcutKey::Digit0 => cmd("key.zoom_fit", "viewer.zoom.fit"),
            _ => None,
        };
    }

    match key {
        ShortcutKey::F1 | ShortcutKey::Question => cmd("key.help", "viewer.help"),
        ShortcutKey::Slash if mods.shift => cmd("key.help", "viewer.help"),
        ShortcutKey::F11 => cmd("key.fullscreen", "viewer.fullscreen.toggle"),
        ShortcutKey::Left => cmd("key.prev", "viewer.nav.prev"),
        ShortcutKey::Right => cmd("key.next", "viewer.nav.next"),
        ShortcutKey::Up => Some(ShortcutAction::Nav(NavKeyAction::Up)),
        ShortcutKey::Down => Some(ShortcutAction::Nav(NavKeyAction::Down)),
        ShortcutKey::PageUp => Some(ShortcutAction::Nav(NavKeyAction::PageUp)),
        ShortcutKey::PageDown => Some(ShortcutAction::Nav(NavKeyAction::PageDown)),
        ShortcutKey::Home => Some(ShortcutAction::Nav(NavKeyAction::Home)),
        ShortcutKey::End => Some(ShortcutAction::Nav(NavKeyAction::End)),
        ShortcutKey::Space => cmd("key.slideshow", "viewer.slideshow.toggle"),
        ShortcutKey::Delete => cmd("key.delete", "viewer.trash"),
        ShortcutKey::Plus | ShortcutKey::Equals => cmd("key.zoom_in", "viewer.zoom.in"),
        ShortcutKey::Minus => cmd("key.zoom_out", "viewer.zoom.out"),
        ShortcutKey::Digit1 => cmd("key.zoom_actual", "viewer.zoom.actual"),
        ShortcutKey::Digit0 => cmd("key.zoom_fit", "viewer.zoom.fit"),
        ShortcutKey::Char('r') if !mods.shift => cmd("key.rotate_right", "viewer.rotate.right"),
        ShortcutKey::Char('l') if !mods.shift => cmd("key.rotate_left", "viewer.rotate.left"),
        ShortcutKey::Char('f') if !mods.shift => cmd("key.filmstrip", "viewer.filmstrip.toggle"),
        ShortcutKey::Char('e') if !mods.shift => cmd("key.extra_tools", "viewer.extraTools.toggle"),
        _ => None,
    }
}

const fn cmd(control_id: &'static str, command_id: &'static str) -> Option<ShortcutAction> {
    Some(ShortcutAction::Command { control_id, command_id })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_viewer_navigation_zoom_file_and_trash_shortcuts() {
        let none = ShortcutModifiers::default();
        let ctrl = ShortcutModifiers { command: true, shift: false, alt: false };
        let ctrl_shift = ShortcutModifiers { command: true, shift: true, alt: false };

        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Char('o'), ctrl), cmd("key.open", "viewer.openRequest"));
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Char('z'), ctrl), cmd("key.undo", "engine.history.undo"));
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Char('z'), ctrl_shift), cmd("key.redo", "engine.history.redo"));
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Char('y'), ctrl), cmd("key.redo", "engine.history.redo"));
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Char('e'), ctrl_shift), cmd("key.export", "viewer.export"));
        assert_eq!(
            resolve_viewer_shortcut(ShortcutKey::Char('c'), ctrl_shift),
            cmd("key.copy_path", "viewer.copyPath")
        );
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Char('c'), ctrl), cmd("key.copy_image", "viewer.copyImage"));
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Left, none), cmd("key.prev", "viewer.nav.prev"));
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Right, none), cmd("key.next", "viewer.nav.next"));
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Space, none), cmd("key.slideshow", "viewer.slideshow.toggle"));
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Delete, none), cmd("key.delete", "viewer.trash"));
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Plus, none), cmd("key.zoom_in", "viewer.zoom.in"));
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Minus, none), cmd("key.zoom_out", "viewer.zoom.out"));
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Digit1, none), cmd("key.zoom_actual", "viewer.zoom.actual"));
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Digit0, none), cmd("key.zoom_fit", "viewer.zoom.fit"));
        assert_eq!(
            resolve_viewer_shortcut(ShortcutKey::Char('r'), none),
            cmd("key.rotate_right", "viewer.rotate.right")
        );
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Char('l'), none), cmd("key.rotate_left", "viewer.rotate.left"));
        assert_eq!(
            resolve_viewer_shortcut(ShortcutKey::Char('f'), none),
            cmd("key.filmstrip", "viewer.filmstrip.toggle")
        );
        assert_eq!(
            resolve_viewer_shortcut(ShortcutKey::Char('e'), none),
            cmd("key.extra_tools", "viewer.extraTools.toggle")
        );
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::F11, none), cmd("key.fullscreen", "viewer.fullscreen.toggle"));
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Comma, ctrl), cmd("key.settings", "settings.open"));
        assert_eq!(
            resolve_viewer_shortcut(ShortcutKey::Escape, none),
            Some(ShortcutAction::DismissOverlayOrFullscreen)
        );
    }

    #[test]
    fn resolves_directional_and_pagination_shortcuts() {
        let none = ShortcutModifiers::default();
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Up, none), Some(ShortcutAction::Nav(NavKeyAction::Up)));
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Down, none), Some(ShortcutAction::Nav(NavKeyAction::Down)));
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::PageUp, none), Some(ShortcutAction::Nav(NavKeyAction::PageUp)));
        assert_eq!(
            resolve_viewer_shortcut(ShortcutKey::PageDown, none),
            Some(ShortcutAction::Nav(NavKeyAction::PageDown))
        );
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::Home, none), Some(ShortcutAction::Nav(NavKeyAction::Home)));
        assert_eq!(resolve_viewer_shortcut(ShortcutKey::End, none), Some(ShortcutAction::Nav(NavKeyAction::End)));
    }
}
