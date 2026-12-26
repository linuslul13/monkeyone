//! Snowflakes, hearts and stars that fall through the window on holidays.

use std::sync::OnceLock;

use iced::advanced::svg::{Handle, Renderer as _, Svg};
use iced::advanced::{layout, mouse, renderer, widget::Tree, Layout, Renderer as _, Widget};
use iced::{Element, Length, Radians, Rectangle, Renderer, Size, Theme};

use crate::season::{Party, Shape};

/// Seconds until the last piece has left the window.
pub const DURATION: f32 = 6.0;
const PIECES: usize = 32;

pub struct Confetti {
    party: Party,
    /// Seconds since the first piece started.
    time: f32,
}

pub fn confetti<'a, Message: 'a>(party: Party, time: f32) -> Element<'a, Message> {
    Element::new(Confetti { party, time })
}

fn handle(shape: Shape) -> Handle {
    static HANDLES: OnceLock<[Handle; 5]> = OnceLock::new();
    let all = HANDLES.get_or_init(|| {
        [
            // same drawings as on the website
            "M12.43 11.26 21.09 16.26 20.24 17.74 11.57 12.74ZM17.57 14.61 18.71 18.84 17.26 19.23 16.13 14.99ZM16.66 14.08 20.89 12.94 21.28 14.39 17.04 15.52ZM12.85 12.00 12.85 22.00 11.15 22.00 11.15 12.00ZM12.53 18.13 9.43 21.23 8.37 20.17 11.47 17.07ZM12.53 17.07 15.63 20.17 14.57 21.23 11.47 18.13ZM12.43 12.74 3.76 17.74 2.91 16.26 11.57 11.26ZM6.96 15.52 2.72 14.39 3.11 12.94 7.34 14.08ZM7.87 14.99 6.74 19.23 5.29 18.84 6.43 14.61ZM11.58 12.74 2.91 7.74 3.76 6.26 12.42 11.26ZM6.43 9.39 5.29 5.16 6.74 4.77 7.87 9.01ZM7.34 9.92 3.11 11.06 2.72 9.61 6.96 8.48ZM11.15 12.00 11.15 2.00 12.85 2.00 12.85 12.00ZM11.47 5.87 14.57 2.77 15.63 3.83 12.53 6.93ZM11.47 6.93 8.37 3.83 9.43 2.77 12.53 5.87ZM11.57 11.26 20.24 6.26 21.09 7.74 12.43 12.74ZM17.04 8.48 21.28 9.61 20.89 11.06 16.66 9.92ZM16.13 9.01 17.26 4.77 18.71 5.16 17.57 9.39Z",
            "M12 21C5 15.500 2.500 12 2.500 8.300 2.500 5.300 4.800 3 7.600 3c1.800 0 3.400.9 4.400 2.400C13 3.900 14.600 3 16.400 3c2.800 0 5.100 2.300 5.100 5.300 0 3.700-2.500 7.200-9.500 12.700Z",
            "m12 2 2.900 6.500 7.100.7-5.300 4.700 1.500 7L12 17.300 5.800 20.900l1.500-7L2 9.200l7.100-.7Z",
            "M20 3C9 3 4 8.500 4 15c0 1.500.3 2.800.8 4L3 21l1 1 2.200-2.200c1 .5 2.200.7 3.300.7C16 20.500 21 14 20 3Z",
            "M12 4a8 8 0 1 1 0 16 8 8 0 0 1 0-16Z",
        ]
        .map(|d| Handle::from_memory(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="{d}"/></svg>"#).into_bytes()))
    });
    all[shape as usize].clone()
}

/// A number from 0 to 1 that looks random but is the same in every frame.
fn chance(piece: usize, property: u32) -> f32 {
    let x = (piece as f32 * 12.9898 + property as f32 * 78.233).sin() * 43758.547;
    x - x.floor()
}

impl<Message> Widget<Message, Theme, Renderer> for Confetti {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&self, _tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let area = layout.bounds();
        renderer.with_layer(area, |renderer| {
            for i in 0..PIECES {
                let size = 9.0 + chance(i, 1) * 12.0;
                let start = chance(i, 2) * 1.6;
                let progress = (self.time - start) / (2.4 + chance(i, 3) * 2.0);
                if !(0.0..1.0).contains(&progress) {
                    continue;
                }
                let bounds = Rectangle {
                    x: area.x + chance(i, 4) * area.width + (chance(i, 5) - 0.5) * 120.0 * progress,
                    y: area.y - size + (area.height + size) * progress,
                    width: size,
                    height: size,
                };
                let svg = Svg::new(handle(self.party.shape))
                    .color(self.party.colors[i % self.party.colors.len()])
                    .rotation(Radians((chance(i, 6) - 0.5) * 8.0 * progress));
                renderer.draw_svg(svg, bounds);
            }
        });
    }
}
