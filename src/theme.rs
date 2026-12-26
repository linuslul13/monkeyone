//! Apple Human Interface Guidelines–style palette and widget styles
//! (system colours, grouped inset lists, capsule buttons, filled fields).

use iced::border::Radius;
use iced::widget::{button, container, scrollable, text_input, toggler};
use iced::{color, Background, Border, Color, Font, Shadow, Theme, Vector};

pub const FONT: Font = Font::with_name("Inter");
pub const MEDIUM: Font = Font {
    weight: iced::font::Weight::Medium,
    ..FONT
};
pub const SEMIBOLD: Font = Font {
    weight: iced::font::Weight::Semibold,
    ..FONT
};
pub const BOLD: Font = Font {
    weight: iced::font::Weight::Bold,
    ..FONT
};

/// Type ramp (macOS/iOS sizes, slightly tightened for a desktop popover).
pub mod size {
    pub const LARGE_TITLE: u16 = 26;
    pub const TITLE: u16 = 20;
    pub const HEADLINE: u16 = 15;
    pub const BODY: u16 = 14;
    pub const SUB: u16 = 12;
    pub const CAPTION: u16 = 11;
}

pub const RADIUS_CARD: f32 = 12.0;
pub const RADIUS_TILE: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color,
    pub card: Color,
    pub card_hover: Color,
    pub elevated: Color,
    pub separator: Color,
    pub label: Color,
    pub secondary: Color,
    pub tertiary: Color,
    pub fill: Color,
    pub fill_strong: Color,
    /// Brand colour (darker on light): primary actions, focus.
    pub accent: Color,
    pub blue: Color,
    pub green: Color,
    pub orange: Color,
    pub red: Color,
    pub indigo: Color,
    /// WireGuard profiles (idle tile).
    pub teal: Color,
    pub gray: Color,
    pub scrim: Color,
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                dark,
                bg: color!(0x071124),
                card: color!(0x111e38),
                card_hover: color!(0x1a2a4a),
                elevated: color!(0x14233f),
                separator: Color { a: 0.55, ..color!(0x545458) },
                label: Color::WHITE,
                secondary: Color { a: 0.6, ..color!(0xebebf5) },
                tertiary: Color { a: 0.3, ..color!(0xebebf5) },
                fill: Color { a: 0.24, ..color!(0x767680) },
                fill_strong: Color { a: 0.36, ..color!(0x767680) },
                accent: color!(0x2f7dff),
                blue: color!(0x0a84ff),
                green: color!(0x30d158),
                orange: color!(0xff9f0a),
                red: color!(0xff453a),
                indigo: color!(0x5e5ce6),
                teal: color!(0x40c8e0),
                gray: color!(0x8e8e93),
                scrim: Color { a: 0.5, ..Color::BLACK },
            }
        } else {
            Self {
                dark,
                bg: color!(0xf3f6fc),
                card: Color::WHITE,
                card_hover: color!(0xf6f8fd),
                elevated: Color::WHITE,
                separator: Color { a: 0.29, ..color!(0x3c3c43) },
                label: color!(0x08152e),
                secondary: Color { a: 0.6, ..color!(0x3c3c43) },
                tertiary: Color { a: 0.3, ..color!(0x3c3c43) },
                fill: Color { a: 0.12, ..color!(0x767680) },
                fill_strong: Color { a: 0.2, ..color!(0x767680) },
                accent: color!(0x073ccf),
                blue: color!(0x007aff),
                green: color!(0x34c759),
                orange: color!(0xff9500),
                red: color!(0xff3b30),
                indigo: color!(0x5856d6),
                teal: color!(0x30b0c7),
                gray: color!(0x8e8e93),
                scrim: Color { a: 0.28, ..Color::BLACK },
            }
        }
    }

    pub fn iced_theme(&self) -> Theme {
        Theme::custom(
            "MonkeyOne".into(),
            iced::theme::Palette {
                background: self.bg,
                text: self.label,
                primary: self.accent,
                success: self.green,
                danger: self.red,
            },
        )
    }
}

pub fn alpha(c: Color, a: f32) -> Color {
    Color { a: c.a * a, ..c }
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

// --- containers ----------------------------------------------------------------

pub fn window_bg(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(p.bg.into()),
        text_color: Some(p.label),
        ..Default::default()
    }
}

pub fn card(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(p.card.into()),
        border: Border { radius: RADIUS_CARD.into(), ..Default::default() },
        ..Default::default()
    }
}

/// Hero card for an active connection: subtle tint of the state colour.
pub fn hero(p: Palette, tint: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(mix(p.card, tint, if p.dark { 0.10 } else { 0.07 }).into()),
        border: Border {
            radius: 16.0.into(),
            width: 1.0,
            color: alpha(tint, 0.28),
        },
        shadow: Shadow {
            color: Color { a: if p.dark { 0.0 } else { 0.06 }, ..Color::BLACK },
            offset: Vector::new(0.0, 2.0),
            blur_radius: 10.0,
        },
        ..Default::default()
    }
}

pub fn tile(c: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(c.into()),
        border: Border { radius: RADIUS_TILE.into(), ..Default::default() },
        ..Default::default()
    }
}

pub fn circle(c: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(c.into()),
        border: Border { radius: 999.0.into(), ..Default::default() },
        ..Default::default()
    }
}

pub fn separator(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(p.separator.into()),
        ..Default::default()
    }
}

pub fn scrim(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(p.scrim.into()),
        ..Default::default()
    }
}

pub fn sheet(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(p.elevated.into()),
        border: Border {
            radius: 14.0.into(),
            width: if p.dark { 1.0 } else { 0.0 },
            color: alpha(Color::WHITE, 0.08),
        },
        shadow: Shadow {
            color: Color { a: 0.35, ..Color::BLACK },
            offset: Vector::new(0.0, 12.0),
            blur_radius: 40.0,
        },
        text_color: Some(p.label),
    }
}

pub fn pill(c: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(alpha(c, 0.16).into()),
        text_color: Some(c),
        border: Border { radius: 999.0.into(), ..Default::default() },
        ..Default::default()
    }
}

// --- buttons ---------------------------------------------------------------------

/// Filled capsule (primary / destructive).
pub fn filled(c: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let bg = match status {
            button::Status::Hovered => mix(c, Color::WHITE, 0.08),
            button::Status::Pressed => mix(c, Color::BLACK, 0.12),
            button::Status::Disabled => alpha(c, 0.4),
            button::Status::Active => c,
        };
        button::Style {
            background: Some(bg.into()),
            text_color: Color::WHITE,
            border: Border { radius: 999.0.into(), ..Default::default() },
            shadow: Shadow::default(),
        }
    }
}

/// Tinted capsule — the iOS 15+ "gray/tinted" button.
pub fn tinted(c: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let a = match status {
            button::Status::Hovered => 0.22,
            button::Status::Pressed => 0.30,
            _ => 0.15,
        };
        button::Style {
            background: Some(alpha(c, a).into()),
            text_color: if status == button::Status::Disabled { alpha(c, 0.4) } else { c },
            border: Border { radius: 999.0.into(), ..Default::default() },
            shadow: Shadow::default(),
        }
    }
}

/// Neutral gray capsule (secondary actions in sheets).
pub fn gray(p: Palette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| button::Style {
        background: Some(
            match status {
                button::Status::Hovered | button::Status::Pressed => p.fill_strong,
                _ => p.fill,
            }
            .into(),
        ),
        text_color: p.label,
        border: Border { radius: 999.0.into(), ..Default::default() },
        shadow: Shadow::default(),
    }
}

/// Borderless text/icon button.
pub fn plain(c: Color, p: Palette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| button::Style {
        background: match status {
            button::Status::Hovered => Some(p.fill.into()),
            button::Status::Pressed => Some(p.fill_strong.into()),
            _ => None,
        },
        text_color: c,
        border: Border { radius: 999.0.into(), ..Default::default() },
        shadow: Shadow::default(),
    }
}

/// A full-width list row inside a grouped card.
pub fn row(p: Palette, first: bool, last: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let r = RADIUS_CARD;
        button::Style {
            background: Some(
                match status {
                    button::Status::Hovered => p.card_hover,
                    button::Status::Pressed => mix(p.card, p.fill_strong, 0.6),
                    _ => p.card,
                }
                .into(),
            ),
            text_color: p.label,
            border: Border {
                radius: Radius {
                    top_left: if first { r } else { 0.0 },
                    top_right: if first { r } else { 0.0 },
                    bottom_right: if last { r } else { 0.0 },
                    bottom_left: if last { r } else { 0.0 },
                },
                ..Default::default()
            },
            shadow: Shadow::default(),
        }
    }
}

// --- inputs ----------------------------------------------------------------------

pub fn field(p: Palette) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_, status| text_input::Style {
        background: Background::Color(p.fill),
        border: Border {
            radius: 10.0.into(),
            width: if matches!(status, text_input::Status::Focused) { 2.0 } else { 0.0 },
            color: alpha(p.accent, 0.8),
        },
        icon: p.secondary,
        placeholder: p.secondary,
        value: p.label,
        selection: alpha(p.accent, 0.35),
    }
}

pub fn switch(p: Palette) -> impl Fn(&Theme, toggler::Status) -> toggler::Style {
    move |_, status| {
        let (on, hovered) = match status {
            toggler::Status::Active { is_toggled } => (is_toggled, false),
            toggler::Status::Hovered { is_toggled } => (is_toggled, true),
            toggler::Status::Disabled => (false, false),
        };
        let off = if hovered { p.fill_strong } else { alpha(p.fill_strong, if p.dark { 1.4 } else { 1.0 }) };
        toggler::Style {
            background: if on { p.green } else { off },
            background_border_width: 0.0,
            background_border_color: Color::TRANSPARENT,
            foreground: Color::WHITE,
            foreground_border_width: if p.dark { 0.0 } else { 0.5 },
            foreground_border_color: Color { a: 0.08, ..Color::BLACK },
        }
    }
}

pub fn scroll(p: Palette) -> impl Fn(&Theme, scrollable::Status) -> scrollable::Style {
    move |_, status| {
        let active = !matches!(status, scrollable::Status::Active);
        let rail = scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable::Scroller {
                color: if active { alpha(p.secondary, 0.7) } else { alpha(p.secondary, 0.25) },
                border: Border { radius: 999.0.into(), ..Default::default() },
            },
        };
        scrollable::Style {
            container: container::Style::default(),
            vertical_rail: rail,
            horizontal_rail: rail,
            gap: None,
        }
    }
}
