//! SF-Symbols-inspired glyphs (drawn in black, tinted at render time) and
//! the rasterised tray icons.

use iced::widget::svg;

use crate::model::Phase;
use crate::season::Edition;

const SHIELD: &str = "M12 2.6 19.6 5.5v5.7c0 4.8-3.2 9-7.6 10.4-4.4-1.4-7.6-5.6-7.6-10.4V5.5Z";

fn wrap(body: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">{body}</svg>"#)
}

fn stroke(d: &str, w: f32) -> String {
    wrap(&format!(
        r#"<path d="{d}" fill="none" stroke="black" stroke-width="{w}" stroke-linecap="round" stroke-linejoin="round"/>"#
    ))
}

#[derive(Debug, Clone, Copy)]
pub enum Icon {
    Shield,
    ShieldCheck,
    Plus,
    Info,
    Search,
    Pause,
    Play,
    Restart,
    Close,
    Power,
    Key,
    Trash,
    ArrowDown,
    ArrowUp,
    Clock,
    Doc,
    List,
    Copy,
    Back,
    Bolt,
    External,
}

impl Icon {
    fn source(self) -> String {
        match self {
            Icon::Shield => wrap(&format!(r#"<path d="{SHIELD}" fill="black"/>"#)),
            Icon::ShieldCheck => wrap(&format!(
                r#"<path d="{SHIELD}" fill="black"/><path d="m8.4 12.1 2.6 2.6 4.8-5.2" fill="none" stroke="white" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>"#
            )),
            Icon::External => stroke("M8 16 16.5 7.5M9.5 7.5h7v7", 2.0),
            Icon::Plus => stroke("M12 5v14M5 12h14", 2.2),
            Icon::Info => wrap(
                r#"<circle cx="12" cy="12" r="9" fill="none" stroke="black" stroke-width="1.7"/><circle cx="12" cy="7.9" r="1.25" fill="black"/><path d="M12 11v6" stroke="black" stroke-width="2" stroke-linecap="round"/>"#,
            ),
            Icon::Search => stroke("M10.5 4a6.5 6.5 0 1 1 0 13 6.5 6.5 0 0 1 0-13ZM15.5 15.5 20 20", 2.0),
            Icon::Pause => wrap(
                r#"<rect x="6.5" y="5" width="3.6" height="14" rx="1.2"/><rect x="13.9" y="5" width="3.6" height="14" rx="1.2"/>"#,
            ),
            Icon::Play => wrap(r#"<path d="M7.5 5.2v13.6c0 .8.9 1.3 1.6.9l10.6-6.8c.6-.4.6-1.3 0-1.7L9.1 4.3c-.7-.4-1.6.1-1.6.9Z"/>"#),
            Icon::Restart => stroke("M19 12a7 7 0 1 1-2.05-4.95M19 4.5V8h-3.5", 2.0),
            Icon::Close => stroke("M7 7l10 10M17 7 7 17", 2.2),
            Icon::Power => stroke("M12 3.5v7.5M7.05 6.4a7.5 7.5 0 1 0 9.9 0", 2.1),
            Icon::Key => stroke("M14.5 4a5 5 0 1 1-4.6 7l-5.4 5.4V19.5h3v-2h2v-2h2l1.2-1.2A5 5 0 0 1 14.5 4ZM16 8.5h.01", 1.9),
            Icon::Trash => stroke("M4.5 6.5h15M9.5 6.5V4.5h5v2M6.5 6.5l.9 12.2c.1 1 .9 1.8 1.9 1.8h5.4c1 0 1.8-.8 1.9-1.8l.9-12.2M10 10.5v6M14 10.5v6", 1.8),
            Icon::ArrowDown => stroke("M12 4.5v15M6 13.5l6 6 6-6", 2.2),
            Icon::ArrowUp => stroke("M12 19.5v-15M6 10.5l6-6 6 6", 2.2),
            Icon::Clock => stroke("M12 3.5a8.5 8.5 0 1 1 0 17 8.5 8.5 0 0 1 0-17ZM12 7.5V12l3 2", 1.9),
            Icon::List => stroke("M9 6.5h10.5M9 12h10.5M9 17.5h10.5M4.75 6.5h.01M4.75 12h.01M4.75 17.5h.01", 2.1),
            Icon::Copy => stroke("M9 9h9.5a1.5 1.5 0 0 1 1.5 1.5V19a1.5 1.5 0 0 1-1.5 1.5H10A1.5 1.5 0 0 1 8.5 19V9.5M15.5 9V5a1.5 1.5 0 0 0-1.5-1.5H5.5A1.5 1.5 0 0 0 4 5v8.5A1.5 1.5 0 0 0 5.5 15H8.5", 1.8),
            Icon::Back => stroke("M15 5 8 12l7 7", 2.4),
            Icon::Bolt => wrap(r#"<path d="M13.4 2.5 5.3 13.1c-.4.5 0 1.2.6 1.2h5l-1.3 7c-.1.6.6.9 1 .4l8.1-10.6c.4-.5 0-1.2-.6-1.2h-5l1.3-7c.1-.6-.6-.9-1-.4Z"/>"#),
            Icon::Doc => stroke("M7 3.5h6.5l4.5 4.5v11a1.5 1.5 0 0 1-1.5 1.5h-9.5A1.5 1.5 0 0 1 5.5 19V5A1.5 1.5 0 0 1 7 3.5ZM13.5 3.5V8H18", 1.8),
        }
    }

    pub fn handle(self) -> svg::Handle {
        svg::Handle::from_memory(self.source().into_bytes())
    }
}

// --- tray icon ---------------------------------------------------------------

/// The monkey from the logo, about 418 × 350 units.
const SYMBOL: &str = "M 108.6 351.9 C 108.3 348.5 108 330.8 108 312.5 L 108 279.3 97.2 278.7 C 71.9 277.3 46.1 264.8 30.7 246.4 C -6 202.9 9 138.4 58.7 125.6 C 68.9 122.9 88.3 123.9 98.5 127.6 C 102.9 129.2 93.3 120.8 87.4 117.9 L 81.3 114.9 82.1 110.7 C 86 90 97 75.2 119.3 60.2 C 137.5 48.1 155.8 40.3 178 35.3 C 188.1 33 191.8 32.6 208.3 32.6 L 227.2 32.5 222.5 28.4 C 219.9 26.1 213.2 21.6 207.4 18.4 C 201.7 15.1 197.1 12.2 197 11.9 C 196.9 9.3 221.1 8.4 235 10.5 C 283.2 17.5 316.5 39.2 338.2 77.7 C 339.9 80.7 341.4 82.9 341.7 82.6 C 342.2 82.1 338.9 75.5 334.6 68.7 C 327.2 56.9 326.4 55.4 328.5 57 C 364.6 84.2 379.3 112.7 372.1 141.5 C 369.8 150.9 368.7 149.4 383.7 157.6 C 400.9 167.1 406.9 173.8 407.3 184.3 C 407.5 187.9 408.4 191 410.4 194.4 C 417.4 206 420.9 222.4 417.6 227.4 C 416.3 229.5 416.2 230.3 417.2 231.9 C 419.7 236 414.2 254.8 406.7 267.5 C 401.8 275.9 398.9 279.5 391.2 287.4 C 372.8 306.3 351.3 317.1 320.1 323 C 284.9 329.8 271 336.9 260.2 353.8 L 257.5 358 237.2 358 L 217 358 217 225 L 217 92 207.9 92 L 198.8 92 184.1 101.2 C 176.1 106.2 153.4 121.1 133.8 134.2 L 98.1 157.9 91.8 155.2 C 86.3 152.9 84.2 152.5 75 152.5 C 65.2 152.5 64.1 152.7 57.9 155.7 C 33.4 167.7 27.6 200.8 45.4 226.9 C 57.2 244.1 78.4 256.2 99.7 257.7 L 108.2 258.3 106 253.9 C 103 248 101.7 246.6 94 241.5 C 74.5 228.4 65.3 210.3 70 194.1 L 70.9 190.8 66.8 191.3 C 64.5 191.6 61.4 192.8 59.9 193.9 C 55.4 197.3 55 196.6 57.5 188.2 C 60.5 178.2 69 171.9 79.4 171.8 C 88.1 171.7 98.6 178.6 103.1 187.2 L 105 190.9 121.8 180.3 C 144.2 166.1 147.6 164 148.4 164 C 148.7 164 149 207.7 149 261 L 149 358 129.1 358 L 109.3 358 108.6 351.9 Z M 340.1 288.5 C 366.6 283.8 389.6 266.6 399 244.3 C 400.6 240.6 401.7 237.3 401.5 237 C 401.3 236.6 397.8 236.9 393.8 237.6 C 383.9 239.4 360.9 239.3 351.8 237.6 C 340.2 235.3 328.4 231.3 316.4 225.4 C 309.8 222.2 304.6 220.2 303.6 220.6 C 299.5 222.2 304.4 214.9 309 212.5 C 310.6 211.7 313.1 211 314.6 211 C 316.9 211 317.1 211.2 315.9 212.6 C 314.3 214.6 314.9 215 325.8 219 C 343.6 225.4 367.4 228.3 384.5 226.1 C 395.7 224.6 404 222.3 404 220.7 C 404 214.3 397.2 198.6 391.9 192.5 C 388.9 189.1 388.8 188.7 389.9 185.1 C 391.3 180.3 390.3 177.3 386.3 174.3 C 382.3 171.4 365.9 163.2 358.5 160.5 C 348.3 156.7 346.7 149.5 353.8 139 C 358.2 132.4 358.7 130 356.9 123.7 C 356.2 121 354.9 119.3 352.8 118.2 C 351.1 117.2 342.7 112.5 334.1 107.6 C 308.1 92.7 292.7 87.6 280.2 89.8 C 246.4 95.5 237.7 141.6 265.8 166 C 270.7 170.3 287.6 179 294.5 180.9 C 301.5 182.8 301.7 183.3 296.5 187.6 C 284.1 197.8 280.8 200.9 276.5 206.4 C 263.3 223.5 259.4 245.2 266.9 260.3 C 277.3 281.6 309.4 293.9 340.1 288.5 Z M 373.9 185.7 C 363.3 181.3 358.4 177.2 360.9 174.7 C 363.9 171.7 376.4 176.2 381.4 182.1 C 386.2 187.8 382.9 189.4 373.9 185.7 Z M 312.1 162.9 C 305.2 160.2 300.8 154.5 300.8 148.3 C 300.8 144.5 302.1 142.5 306.5 139.9 L 309.4 138.1 305.7 136.5 C 298.7 133.6 290.6 132 282.8 132 C 274.2 132 274.4 132.1 276.5 128.1 C 283.7 114.1 301.6 115.5 333.5 132.3 C 344.2 137.9 344.7 138.7 341.3 143.8 C 339.8 146.2 337.3 146.3 330.6 144.3 C 329.1 143.9 328.8 144.1 329.5 145.6 C 329.9 146.7 330.5 150.7 330.7 154.5 C 331.2 161.4 331.2 161.6 328.6 162.8 C 325.5 164.2 315.6 164.3 312.1 162.9 Z ";

/// Gray symbol while idle, brand blue with a status badge otherwise.
fn tray_svg(phase: Phase) -> String {
    let symbol = |color: &str, y: f32| {
        format!(r#"<path transform="translate(0 {y}) scale(.0572) translate(-1 -9)" d="{SYMBOL}" fill="{color}" fill-rule="evenodd"/>"#)
    };
    let (fill, glyph) = match phase {
        Phase::Idle => return wrap(&symbol("#9A9AA0", 1.3)),
        Phase::Connected => ("#30D158", r#"<path d="m15.6 18 1.7 1.7 3.1-3.4" fill="none" stroke="white" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>"#),
        Phase::Busy => ("#FF9F0A", r#"<circle cx="15.4" cy="18" r=".95" fill="white"/><circle cx="18" cy="18" r=".95" fill="white"/><circle cx="20.6" cy="18" r=".95" fill="white"/>"#),
        Phase::Auth => ("#0A84FF", r#"<circle cx="18" cy="16.8" r="1.5" fill="none" stroke="white" stroke-width="1.4"/><path d="M18 18.4v2.6" stroke="white" stroke-width="1.5" stroke-linecap="round"/>"#),
        Phase::Paused => ("#8E8E93", r#"<rect x="15.9" y="15.6" width="1.5" height="4.8" rx=".5" fill="white"/><rect x="18.6" y="15.6" width="1.5" height="4.8" rx=".5" fill="white"/>"#),
        Phase::Error => ("#FF3B30", r#"<path d="M18 15.2v3" stroke="white" stroke-width="1.6" stroke-linecap="round"/><circle cx="18" cy="20.6" r=".95" fill="white"/>"#),
    };
    // The mask keeps a transparent gap around the badge, on any panel colour.
    wrap(&format!(
        r##"<mask id="gap" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="24"><rect width="24" height="24" fill="white"/><circle cx="18" cy="18" r="6.6" fill="black"/></mask><g mask="url(#gap)">{}</g><circle cx="18" cy="18" r="5.4" fill="{fill}"/>{glyph}"##,
        symbol("#2F86FF", 0.6)
    ))
}

macro_rules! logos {
    ($edition:expr, $dark:expr, $($name:ident => $file:literal,)*) => {
        match ($edition, $dark) {
            $(
                (Edition::$name, true) => include_bytes!(concat!("../assets/brand/", $file, "-dark.svg")).as_slice(),
                (Edition::$name, false) => include_bytes!(concat!("../assets/brand/", $file, "-light.svg")).as_slice(),
            )*
        }
    };
}

/// Logo with lettering for the window header.
pub fn logo(edition: Edition, dark: bool) -> svg::Handle {
    svg::Handle::from_memory(logos!(edition, dark,
        Original => "logo",
        NewYear => "seasonal/new-year",
        Winter => "seasonal/winter",
        Valentine => "seasonal/valentine",
        StPatrick => "seasonal/st-patrick",
        Spring => "seasonal/spring",
        Easter => "seasonal/easter",
        Summer => "seasonal/summer",
        Pride => "seasonal/pride",
        Oktoberfest => "seasonal/oktoberfest",
        Germany => "seasonal/germany",
        Autumn => "seasonal/autumn",
        Halloween => "seasonal/halloween",
        HalloweenNight => "seasonal/halloween-night",
        BlackFriday => "seasonal/black-friday",
        Cyber => "seasonal/cyber",
        Christmas => "seasonal/christmas",
        MonkeyDay => "seasonal/monkey-day",
    ))
}

pub fn app_icon() -> svg::Handle {
    svg::Handle::from_memory(include_bytes!("../assets/monkeyone.svg").as_slice())
}

/// Straight-alpha RGBA pixels of the tray icon, `size` × `size`.
pub fn tray_rgba(phase: Phase, size: u32) -> Option<Vec<u8>> {
    let tree = resvg::usvg::Tree::from_str(&tray_svg(phase), &resvg::usvg::Options::default()).ok()?;
    let mut pm = resvg::tiny_skia::Pixmap::new(size, size)?;
    let scale = size as f32 / 24.0;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pm.as_mut());
    Some(
        pm.pixels()
            .iter()
            .flat_map(|px| {
                let c = px.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_icons_render_in_every_state() {
        let phases = [Phase::Idle, Phase::Connected, Phase::Busy, Phase::Auth, Phase::Paused, Phase::Error];
        // Panels draw 16 to 22 px: the states must differ even there.
        for size in [16, 22, 64] {
            let icons: Vec<_> = phases.into_iter().map(|p| tray_rgba(p, size).unwrap()).collect();
            for (i, icon) in icons.iter().enumerate() {
                assert_eq!(icon.len(), (size * size * 4) as usize);
                assert!(icon.chunks(4).any(|px| px[3] > 0));
                assert!(!icons[..i].contains(icon));
            }
        }
    }
}
