//! Vector icons. UI chrome never uses text glyphs (✓ ▾ › ⚙ ⌕ …): those depend on
//! the device's fallback fonts, and the bundled JetBrains Mono does not cover them,
//! so a phone without a matching system font drew empty boxes.
use gpui::{Hsla, Pixels, Styled, Svg, Transformation, px, radians, svg};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Check,
    Close,
    Dot,
    Ring,
    ChevronUp,
    ChevronDown,
    ChevronRight,
    ChevronLeft,
    ArrowUp,
    ArrowDown,
    Search,
    Menu,
    Settings,
    Stop,
    Checkbox,
    CheckboxChecked,
    Mail,
    Warning,
    Info,
    Hand,
    Minus,
    Plus,
    Swap,
    Backspace,
    Shift,
    Spinner,
    Refresh,
    Branch,
    Mic,
}

impl Icon {
    fn path(self) -> &'static str {
        match self {
            Icon::Check => "icons/check.svg",
            Icon::Close => "icons/close.svg",
            Icon::Dot => "icons/dot.svg",
            Icon::Ring => "icons/ring.svg",
            Icon::ChevronUp => "icons/chevron-up.svg",
            Icon::ChevronDown => "icons/chevron-down.svg",
            Icon::ChevronRight => "icons/chevron-right.svg",
            Icon::ChevronLeft => "icons/chevron-left.svg",
            Icon::ArrowUp => "icons/arrow-up.svg",
            Icon::ArrowDown => "icons/arrow-down.svg",
            Icon::Search => "icons/search.svg",
            Icon::Menu => "icons/menu.svg",
            Icon::Settings => "icons/settings.svg",
            Icon::Stop => "icons/stop.svg",
            Icon::Checkbox => "icons/checkbox.svg",
            Icon::CheckboxChecked => "icons/checkbox-checked.svg",
            Icon::Mail => "icons/mail.svg",
            Icon::Warning => "icons/warning.svg",
            Icon::Info => "icons/info.svg",
            Icon::Hand => "icons/hand.svg",
            Icon::Minus => "icons/minus.svg",
            Icon::Plus => "icons/plus.svg",
            Icon::Swap => "icons/swap.svg",
            Icon::Backspace => "icons/backspace.svg",
            Icon::Shift => "icons/shift.svg",
            Icon::Spinner => "icons/spinner.svg",
            Icon::Refresh => "icons/refresh.svg",
            Icon::Branch => "icons/git-branch.svg",
            Icon::Mic => "icons/microphone.svg",
        }
    }
}

/// A square vector icon drawn in `color`.
pub fn icon(which: Icon, size: impl Into<Pixels>, color: Hsla) -> Svg {
    svg().path(which.path()).size(size.into()).flex_none().text_color(color)
}

/// The activity spinner: a quarter arc turned by `step` eighths of a revolution.
pub fn spinner(step: usize, size: f32, color: Hsla) -> Svg {
    icon(Icon::Spinner, px(size), color)
        .with_transformation(Transformation::rotate(radians(step as f32 * std::f32::consts::FRAC_PI_4)))
}

/// The icon for a text glyph used as UI chrome, if one is bundled.
pub fn for_glyph(glyph: &str) -> Option<Icon> {
    Some(match glyph.trim() {
        "✓" => Icon::Check,
        "✗" | "×" | "✕" => Icon::Close,
        "●" => Icon::Dot,
        "○" | "◇" | "◌" => Icon::Ring,
        "▴" | "⌃" => Icon::ChevronUp,
        "▾" | "⌄" => Icon::ChevronDown,
        "›" => Icon::ChevronRight,
        "‹" => Icon::ChevronLeft,
        "↑" => Icon::ArrowUp,
        "↓" => Icon::ArrowDown,
        "⌕" => Icon::Search,
        "≡" | "▤" => Icon::Menu,
        "⚙" => Icon::Settings,
        "■" => Icon::Stop,
        "☑" => Icon::CheckboxChecked,
        "☐" => Icon::Checkbox,
        "✉" => Icon::Mail,
        "⚠" => Icon::Warning,
        "ⓘ" => Icon::Info,
        "✋" | "⊘" => Icon::Hand,
        "−" => Icon::Minus,
        "+" => Icon::Plus,
        "↻" => Icon::Refresh,
        "↔" => Icon::Swap,
        "⌫" => Icon::Backspace,
        "⇧" | "⬆" => Icon::Shift,
        "⑂" => Icon::Branch,
        "🎤" => Icon::Mic,
        _ => return None,
    })
}

/// A glyph drawn as a vector icon when one exists, else as plain text. `size` is in
/// the same units as `label` text sizes and scales with the font setting.
pub fn glyph(text: impl Into<gpui::SharedString>, color: Hsla, size: f32) -> gpui::AnyElement {
    use gpui::{IntoElement, ParentElement, Styled, div};
    let text: gpui::SharedString = text.into();
    match for_glyph(&text) {
        Some(which) => icon(which, crate::system::fs(size * 1.15), color).into_any_element(),
        None => div().flex_none().text_size(crate::system::fs(size)).text_color(color).child(text).into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn chrome_glyphs_map_to_icons() {
        for g in ["✓", "✗", "×", "●", "○", "▴", "▾", "›", "‹", "↑", "↓", "⌕", "≡", "⚙", "■", "☑", "☐", "⚠", "ⓘ", "✋"] {
            assert!(super::for_glyph(g).is_some(), "{g}");
        }
        assert!(super::for_glyph("·").is_none(), "middle dot is in the bundled font");
    }

    use super::*;

    #[test]
    fn every_icon_has_a_bundled_asset() {
        use gpui::AssetSource;
        for which in [
            Icon::Check, Icon::Close, Icon::Dot, Icon::Ring, Icon::ChevronUp, Icon::ChevronDown, Icon::ChevronRight,
            Icon::ChevronLeft, Icon::ArrowUp, Icon::ArrowDown, Icon::Search, Icon::Menu, Icon::Settings, Icon::Stop,
            Icon::Checkbox, Icon::CheckboxChecked, Icon::Mail, Icon::Warning, Icon::Info, Icon::Hand, Icon::Minus,
            Icon::Plus, Icon::Swap, Icon::Backspace, Icon::Shift, Icon::Spinner, Icon::Refresh, Icon::Branch, Icon::Mic,
        ] {
            let bytes = crate::Assets.load(which.path()).unwrap();
            assert!(bytes.is_some_and(|b| b.starts_with(b"<svg")), "{:?}", which);
        }
    }
}
