//! The looks of the app: five taken from colourways of the AK980, and Catppuccin's four.
//!
//! *Graphite* is the black case with light-grey and graphite caps and yellow Esc, Enter and space
//! bar; *Lavender* the white case with white and lavender caps and sky-blue Esc, Enter and space
//! bar; *Mint* the black case with white letters, black modifiers and mint Esc, Enter and space bar;
//! *Dusk* the black case with caps that fade from black at the top through grey to pink at the
//! bottom; *Frost* the white case with white letters, light blue-grey modifiers and dark slate Esc,
//! Enter, space bar and arrows. Colours have roles as in Catppuccin's style guide: `crust`, `mantle` and `base` are the
//! grounds from the outermost in, `surface0..2` raised things, `overlay0..2` borders and quiet
//! marks, `text`, `subtext1` and `subtext0` the type, and text on the accent is `base`. Every
//! widget style below reads these roles and nothing else, so a colour cannot drift per widget.
//!
//! The Catppuccin flavours use the official palette (github.com/catppuccin/palette, MIT). Where a
//! colour would read below WCAG AA in these roles (Latte's light accents, Frappé's subtext), it is
//! moved towards the text colour just far enough, never further. The keyboard's colourway is chosen
//! apart from the theme; the stage under the drawing adapts so the case always stands out.

use std::sync::RwLock;

use iced::theme::palette::{
    Background, Danger, Extended, Pair, Primary, Secondary, Success, Warning,
};
use iced::{Color, Theme};

mod palettes;
mod styles;

pub use palettes::{
    ACCENTS, DUSK, FLAVOURS, FROST, GRAPHITE, GRAPHITE_KEYS, LAVENDER, LAVENDER_KEYS, MINT,
};
/// The colourways only the tests name; the app reaches them through `COLORWAYS`.
#[cfg(test)]
pub use palettes::{DUSK_KEYS, FROST_KEYS, MINT_KEYS};
pub use styles::{
    banner, card, check, danger, flat, input, list_item, menu, pick, primary, progress, rule_line,
    scroll, secondary, segment, sidebar, slider_style, stage, swatch, switch, toast,
};

use palettes::catppuccin;

/// The colours of the keyboard itself, for its drawing.
#[derive(Clone, Copy, Debug)]
pub struct Colorway {
    pub case: Color,
    pub case_edge: Color,
    /// Letter and number caps, their sides and legends.
    pub alpha: Color,
    pub alpha_side: Color,
    pub alpha_legend: Color,
    /// Modifiers, F5–F8, the navigation and the numpad operators.
    pub modifier: Color,
    pub modifier_side: Color,
    pub modifier_legend: Color,
    /// Esc, both Enters and the space bar.
    pub accent: Color,
    pub accent_side: Color,
    pub accent_legend: Color,
    pub knob: Color,
    /// Caps that fade from the top row to the bottom one (top, middle, bottom) instead of the three
    /// kinds of cap.
    pub gradient: Option<[Color; 3]>,
    /// The arrows wear the accent too.
    pub accent_arrows: bool,
    /// The numpad's Enter wears the accent; otherwise it is a modifier.
    pub accent_numpad_enter: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Roles {
    pub name: &'static str,
    pub dark: bool,
    pub crust: Color,
    pub mantle: Color,
    pub base: Color,
    pub surface0: Color,
    pub surface1: Color,
    pub surface2: Color,
    pub overlay0: Color,
    pub overlay1: Color,
    pub subtext0: Color,
    pub subtext1: Color,
    pub text: Color,
    /// Primary actions and the selection, as a fill.
    pub accent: Color,
    /// Text and icons on an accent fill.
    pub on_accent: Color,
    /// The accent as a line or mark on the page (focus, sliders, switches): 3:1 off the grounds.
    pub accent_mark: Color,
    /// The second colour of the colourway (graphite caps, sky-blue caps), for quiet highlights.
    pub second: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub keyboard: Colorway,
    /// The keyboard drawn has the screen and the knob; otherwise Insert, Print, Scroll and Pause.
    pub screen: bool,
}

const fn hex(v: u32) -> Color {
    Color::from_rgb8((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// WCAG relative luminance of an opaque colour.
pub fn luminance(c: Color) -> f32 {
    let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

/// WCAG contrast ratio, 1 to 21.
pub fn contrast(a: Color, b: Color) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// `fg`, moved towards `toward` in small steps until it stands `min`:1 off every one of
/// `grounds`; unchanged when it already does.
pub fn readable(fg: Color, toward: Color, grounds: &[Color], min: f32) -> Color {
    (0..=20)
        .map(|step| mix(fg, toward, step as f32 / 20.0))
        .find(|c| grounds.iter().all(|g| contrast(*c, *g) >= min))
        .unwrap_or(toward)
}

/// The themes in the order the window offers them; "auto" follows the system's light or dark
/// preference.
pub const THEMES: [(&str, &str); 10] = [
    ("auto", "As the system"),
    ("graphite", "Graphite"),
    ("lavender", "Lavender"),
    ("mint", "Mint"),
    ("dusk", "Dusk"),
    ("frost", "Frost"),
    ("latte", "Catppuccin Latte"),
    ("frappe", "Catppuccin Frappé"),
    ("macchiato", "Catppuccin Macchiato"),
    ("mocha", "Catppuccin Mocha"),
];

/// How the keyboard is drawn: the colourway that suits the theme, or one of the AK980's.
pub const COLORWAYS: [(&str, &str); 6] = [
    ("auto", "As the theme"),
    ("graphite", "Graphite"),
    ("lavender", "Lavender"),
    ("mint", "Mint"),
    ("dusk", "Dusk"),
    ("frost", "Frost"),
];

/// Which AK980 is drawn: the V2 with its screen and knob, or the one with Insert, Print Screen,
/// Scroll Lock and Pause in their place (only the drawing changes).
pub const MODELS: [(&str, &str); 2] =
    [("screen", "Screen and knob"), ("keys", "Insert … Pause keys")];

/// The themes made from a colourway, which keep it under "As the theme".
const OWN: [(&str, Roles); 5] = [
    ("graphite", GRAPHITE),
    ("lavender", LAVENDER),
    ("mint", MINT),
    ("dusk", DUSK),
    ("frost", FROST),
];

pub fn is_catppuccin(theme: &str) -> bool {
    FLAVOURS.iter().any(|f| f.id == theme)
}

pub fn roles_for(
    theme: &str,
    accent: &str,
    colorway: &str,
    model: &str,
    system_dark: bool,
) -> Roles {
    let mut r = match OWN.iter().find(|(id, _)| *id == theme) {
        Some((_, own)) => *own,
        None => match FLAVOURS.iter().find(|f| f.id == theme) {
            Some(f) => catppuccin(f, accent),
            None if system_dark => GRAPHITE,
            None => LAVENDER,
        },
    };
    if let Some((_, own)) = OWN.iter().find(|(id, _)| *id == colorway) {
        r.keyboard = own.keyboard;
    } else if !OWN.iter().any(|(_, own)| own.name == r.name) {
        r.keyboard = if r.dark { GRAPHITE_KEYS } else { LAVENDER_KEYS };
    }
    r.screen = model != "keys";
    r
}

/// The theme made from a keyboard colourway, for "Match the theme to the keyboard".
pub fn theme_for_colorway(colorway: &str) -> Option<&'static str> {
    OWN.iter().find(|(id, _)| *id == colorway).map(|(id, _)| *id)
}

/// How far the case's colour must stand off the stage for the case to read as a shape.
const STAGE_SEPARATION: f32 = 1.4;

/// The ground under the keyboard drawing: the theme's quiet ground, unless the case would melt
/// into it; then the theme's ground nearest to it that sets the case apart.
pub fn stage_ground(r: &Roles) -> Color {
    let case = r.keyboard.case;
    let quiet = mix(r.base, r.crust, 0.6);
    if contrast(case, quiet) >= STAGE_SEPARATION {
        return quiet;
    }
    let grounds = [r.base, r.mantle, r.crust, r.surface0, r.surface1, r.surface2, r.overlay0];
    grounds
        .into_iter()
        .filter(|g| contrast(case, *g) >= STAGE_SEPARATION)
        .min_by(|a, b| contrast(*a, quiet).total_cmp(&contrast(*b, quiet)))
        .unwrap_or_else(|| {
            grounds
                .into_iter()
                .max_by(|a, b| contrast(case, *a).total_cmp(&contrast(case, *b)))
                .unwrap_or(quiet)
        })
}

/// The case's outline: its edge colour moved towards the theme's text until it stands 3:1 off the
/// stage, WCAG's contrast for the outline of a graphic.
pub fn case_outline(r: &Roles) -> Color {
    readable(r.keyboard.case_edge, r.text, &[stage_ground(r)], 3.0)
}

static CURRENT: RwLock<Roles> = RwLock::new(GRAPHITE);

/// The roles of the theme in use; every style function reads them.
pub fn roles() -> Roles {
    *CURRENT.read().unwrap_or_else(|e| e.into_inner())
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    Color::from_rgba(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}

pub fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

fn pair(color: Color, text: Color) -> Pair {
    Pair { color, text }
}

/// Makes `r` current and returns the iced theme built from it, so that even widgets without a
/// style of their own use these colours.
pub fn activate(r: Roles) -> Theme {
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = r;
    let palette = iced::theme::Palette {
        background: r.base,
        text: r.text,
        primary: r.accent,
        success: r.success,
        warning: r.warning,
        danger: r.danger,
    };
    Theme::custom_with_fn(r.name.to_string(), palette, move |_| extended(&r))
}

fn extended(r: &Roles) -> Extended {
    let (on_accent, on_status) = (r.on_accent, r.base);
    let weak = |c: Color| mix(r.base, c, 0.22);
    Extended {
        background: Background {
            base: pair(r.base, r.text),
            weakest: pair(r.crust, r.text),
            weaker: pair(r.mantle, r.text),
            weak: pair(r.surface0, r.text),
            neutral: pair(r.surface1, r.text),
            strong: pair(r.surface2, r.text),
            stronger: pair(r.overlay0, r.text),
            strongest: pair(r.overlay1, r.text),
        },
        primary: Primary {
            base: pair(r.accent, on_accent),
            weak: pair(weak(r.accent), r.text),
            strong: pair(mix(r.accent, r.text, 0.15), on_accent),
        },
        secondary: Secondary {
            base: pair(r.second, r.text),
            weak: pair(weak(r.second), r.text),
            strong: pair(mix(r.second, r.text, 0.2), r.text),
        },
        success: Success {
            base: pair(r.success, on_status),
            weak: pair(weak(r.success), r.text),
            strong: pair(mix(r.success, r.text, 0.15), on_status),
        },
        warning: Warning {
            base: pair(r.warning, on_status),
            weak: pair(weak(r.warning), r.text),
            strong: pair(mix(r.warning, r.text, 0.15), on_status),
        },
        danger: Danger {
            base: pair(r.danger, on_status),
            weak: pair(weak(r.danger), r.text),
            strong: pair(mix(r.danger, r.text, 0.15), on_status),
        },
        is_dark: r.dark,
    }
}

pub fn system_is_dark(mode: iced::theme::Mode) -> bool {
    mode != iced::theme::Mode::Light
}

// ---------------------------------------------------------------- sizes

pub const RADIUS: f32 = 8.0;

pub const RADIUS_SMALL: f32 = 6.0;

pub const SPACE: f32 = 8.0;

pub const PAGE_PAD: f32 = 24.0;

pub const TEXT: f32 = 14.0;

pub const SMALL: f32 = 12.5;

pub const HEADING: f32 = 15.0;

pub const TITLE: f32 = 21.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_readable_in_both_themes() {
        for r in OWN.map(|(_, r)| r) {
            for (ground, gname) in [
                (r.base, "base"),
                (r.surface0, "surface0"),
                (r.mantle, "mantle"),
                (r.surface1, "surface1"),
            ] {
                // WCAG AA: 4.5:1 for text, 3:1 for quiet marks and large text
                assert!(
                    contrast(r.text, ground) >= 7.0,
                    "{} text on {gname}: {}",
                    r.name,
                    contrast(r.text, ground)
                );
                assert!(contrast(r.subtext1, ground) >= 4.5, "{} subtext1 on {gname}", r.name);
                assert!(
                    contrast(r.subtext0, ground) >= 4.5,
                    "{} subtext0 on {gname}: {}",
                    r.name,
                    contrast(r.subtext0, ground)
                );
                assert!(
                    contrast(r.overlay1, ground) >= 3.0,
                    "{} overlay1 on {gname}: {}",
                    r.name,
                    contrast(r.overlay1, ground)
                );
            }
            assert!(
                contrast(r.base, r.accent) >= 4.5,
                "{}: text on the accent {}",
                r.name,
                contrast(r.base, r.accent)
            );
            for (c, n) in [(r.danger, "danger"), (r.success, "success"), (r.warning, "warning")] {
                assert!(
                    contrast(c, r.surface0) >= 3.0,
                    "{} {n}: {}",
                    r.name,
                    contrast(c, r.surface0)
                );
            }
            let k = r.keyboard;
            for (cap, legend, n) in
                [(k.alpha, k.alpha_legend, "alpha"), (k.modifier, k.modifier_legend, "modifier")]
            {
                assert!(
                    contrast(cap, legend) >= 2.0,
                    "{} {n} legends: {}",
                    r.name,
                    contrast(cap, legend)
                );
            }
        }
    }

    /// Every theme the window offers, with every accent a Catppuccin flavour can take.
    fn every_theme() -> Vec<Roles> {
        let mut all: Vec<Roles> = OWN.iter().map(|(_, r)| *r).collect();
        for f in &FLAVOURS {
            all.extend(ACCENTS.iter().map(|(a, _)| roles_for(f.id, a, "auto", "screen", true)));
        }
        all
    }

    #[test]
    fn every_theme_and_accent_meets_wcag_aa() {
        for r in every_theme() {
            let n = format!("{} with accent {:?}", r.name, r.accent);
            for (ground, g) in [
                (r.base, "base"),
                (r.mantle, "mantle"),
                (r.surface0, "surface0"),
                (r.surface1, "surface1"),
            ] {
                for (fg, f, min) in [
                    (r.text, "text", 4.5),
                    (r.subtext1, "subtext1", 4.5),
                    (r.subtext0, "subtext0", 4.5),
                    (r.overlay1, "overlay1", 3.0),
                ] {
                    assert!(
                        contrast(fg, ground) >= min,
                        "{n}: {f} on {g} is {:.2}",
                        contrast(fg, ground)
                    );
                }
            }
            // Hovered buttons and toasts sit on surface2
            assert!(
                contrast(r.text, r.surface2) >= 4.5,
                "{n}: text on surface2 {:.2}",
                contrast(r.text, r.surface2)
            );
            assert!(
                contrast(r.on_accent, r.accent) >= 4.5,
                "{n}: text on the accent {:.2}",
                contrast(r.on_accent, r.accent)
            );
            for (ground, g) in [(r.base, "base"), (r.mantle, "mantle"), (r.surface0, "surface0")] {
                assert!(
                    contrast(r.accent_mark, ground) >= 3.0,
                    "{n}: accent mark on {g} {:.2}",
                    contrast(r.accent_mark, ground)
                );
            }
            for (c, s) in [(r.danger, "danger"), (r.success, "success"), (r.warning, "warning")] {
                assert!(contrast(c, r.surface0) >= 3.0, "{n}: {s} {:.2}", contrast(c, r.surface0));
            }
        }
    }

    #[test]
    fn catppuccin_keeps_its_colours_where_it_can() {
        // Mocha needs no change, so its colours are the palette's own
        let mocha = roles_for("mocha", "mauve", "auto", "screen", true);
        assert_eq!(
            (mocha.accent, mocha.text, mocha.base),
            (hex(0xcba6f7), hex(0xcdd6f4), hex(0x1e1e2e))
        );
        // Latte's yellow keeps its colour as a fill and gets dark text; its marks are a darker yellow
        let latte = roles_for("latte", "yellow", "auto", "screen", false);
        assert_eq!(latte.accent, hex(0xdf8e1d));
        assert!(
            luminance(latte.on_accent) < luminance(latte.accent)
                && luminance(latte.accent_mark) < luminance(latte.accent)
        );
        assert!(
            latte.accent_mark.r > latte.accent_mark.b,
            "the mark keeps the hue: {:?}",
            latte.accent_mark
        );
        // Latte's blue reads under neither white nor black at 4.5:1, so only that fill is darkened
        let blue = roles_for("latte", "blue", "auto", "screen", false);
        assert!(luminance(blue.accent) < luminance(hex(0x1e66f5)) && blue.accent.b > blue.accent.r);
        assert!(
            !latte.dark
                && roles_for("latte", "nonsense", "auto", "screen", false).accent != Color::BLACK
        );
    }

    #[test]
    fn the_keyboard_stands_out_on_every_theme() {
        for theme in THEMES.iter().map(|(t, _)| *t).filter(|t| *t != "auto") {
            for (colorway, _) in COLORWAYS {
                let r = roles_for(theme, "mauve", colorway, "screen", true);
                let ground = stage_ground(&r);
                assert!(
                    contrast(r.keyboard.case, ground) >= STAGE_SEPARATION,
                    "{theme}/{colorway}: case on stage {:.2}",
                    contrast(r.keyboard.case, ground)
                );
                assert!(
                    contrast(case_outline(&r), ground) >= 3.0,
                    "{theme}/{colorway}: outline {:.2}",
                    contrast(case_outline(&r), ground)
                );
            }
        }
        // "As the theme" keeps the pairing the two own themes were made with
        assert_eq!(
            roles_for("graphite", "mauve", "auto", "screen", true).keyboard.case,
            GRAPHITE_KEYS.case
        );
        assert_eq!(
            roles_for("latte", "mauve", "auto", "screen", false).keyboard.case,
            LAVENDER_KEYS.case
        );
        assert_eq!(
            roles_for("dusk", "mauve", "auto", "screen", true).keyboard.case,
            DUSK_KEYS.case
        );
        assert_eq!(roles_for("frost", "mauve", "mint", "keys", true).keyboard.case, MINT_KEYS.case);
        assert!(!roles_for("frost", "mauve", "mint", "keys", true).screen);
    }

    #[test]
    fn every_label_is_translated() {
        // These tables are translated where they are shown, so the source scan in ak980-core misses them
        let uk = ak980_core::i18n::catalog("uk").expect("the Ukrainian catalog");
        for (_, label) in THEMES.iter().chain(&COLORWAYS).chain(&ACCENTS).chain(&MODELS) {
            assert!(uk.contains_key(*label), "{label:?} has no Ukrainian translation");
        }
    }

    #[test]
    fn grounds_step_from_the_outside_in() {
        // Dark: crust < mantle < base < surfaces; light: the surfaces are the brightest
        let l = |c: Color| luminance(c);
        assert!(l(GRAPHITE.crust) < l(GRAPHITE.mantle) && l(GRAPHITE.mantle) < l(GRAPHITE.base));
        assert!(
            l(GRAPHITE.base) < l(GRAPHITE.surface0) && l(GRAPHITE.surface0) < l(GRAPHITE.surface1)
        );
        assert!(l(LAVENDER.crust) < l(LAVENDER.mantle) && l(LAVENDER.mantle) < l(LAVENDER.base));
        assert!(l(LAVENDER.surface0) > l(LAVENDER.base));
    }
}
