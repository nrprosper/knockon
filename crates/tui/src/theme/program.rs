use ratatui::style::Color;

use super::Shade;
use super::contrast::contrast;

/// The place of "no colour chosen", after the 16 that programs name by number.
const UNSET: usize = 16;
const LEAST_CONTRAST: f64 = 3.0;
const WHITE: Shade = (0xffffff, 231);
const BLACK: Shade = (0x1b1b1e, 234);

/// The 16 basic colours of a terminal, chosen to be readable on knockon's own background.
#[derive(Clone, Copy, Debug)]
pub struct ProgramColours {
    backs: [Color; UNSET],
    /// First by background, then by the colour that was asked for.
    fronts: [[Color; UNSET + 1]; UNSET + 1],
}

impl ProgramColours {
    pub(super) fn new(
        basic: &[Shade; UNSET],
        text: Shade,
        base: Shade,
        color: impl Fn(Shade) -> Color,
    ) -> Self {
        let shade = |index: usize, unset| basic.get(index).copied().unwrap_or(unset);
        Self {
            backs: basic.map(&color),
            fronts: std::array::from_fn(|back| {
                let back = shade(back, base);
                std::array::from_fn(|front| color(readable(shade(front, text), back)))
            }),
        }
    }

    /// Nothing for colours outside the 16, which programs choose together.
    pub fn front(&self, front: Option<u8>, back: Option<u8>) -> Option<Color> {
        let place = |index: Option<u8>| index.map_or(UNSET, usize::from);
        self.fronts.get(place(back))?.get(place(front)).copied()
    }

    pub fn back(&self, index: u8) -> Option<Color> {
        self.backs.get(usize::from(index)).copied()
    }
}

fn readable(front: Shade, back: Shade) -> Shade {
    if contrast(front.0, back.0) >= LEAST_CONTRAST {
        front
    } else if contrast(WHITE.0, back.0) > contrast(BLACK.0, back.0) {
        WHITE
    } else {
        BLACK
    }
}

#[cfg(test)]
mod tests {
    use super::super::{DARK, LIGHT};
    use super::*;

    #[test]
    fn programs_can_be_read_whatever_they_choose() {
        for palette in [&DARK, &LIGHT] {
            let backs = palette.program.iter().chain([&palette.base]);
            for back in backs {
                for front in palette.program.iter().chain([&palette.text]) {
                    let shown = readable(*front, *back);
                    let contrast = contrast(shown.0, back.0);
                    assert!(contrast >= LEAST_CONTRAST, "{:x} on {:x}", shown.0, back.0);
                }
            }
            // Red to cyan, grey, and their bright versions are the usual ones.
            for index in (1..=6).chain(8..=14) {
                let front = palette.program[index];
                assert!(contrast(front.0, palette.base.0) >= 4.5, "{index}");
            }
        }
    }
}
