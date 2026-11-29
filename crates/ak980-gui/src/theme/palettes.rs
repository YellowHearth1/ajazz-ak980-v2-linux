//! The colours of the themes and the keyboard's colourways: five from AK980 colourways and
//! Catppuccin's four flavours with their fourteen accents.

use iced::Color;

use super::{Colorway, Roles, contrast, hex, mix, readable};

/// The black AK980 V2: light-grey letters, graphite modifiers, yellow Esc, Enter and space bar.
pub const GRAPHITE_KEYS: Colorway = Colorway {
    case: hex(0x141416),
    case_edge: hex(0x2A2B2F),
    alpha: hex(0xD8D8D4),
    alpha_side: hex(0xB6B6B1),
    alpha_legend: hex(0x1B1B1D),
    modifier: hex(0x7B7C7F),
    modifier_side: hex(0x616265),
    modifier_legend: hex(0x141416),
    accent: hex(0xF3D230),
    accent_side: hex(0xCFAF18),
    accent_legend: hex(0x1B1B1D),
    knob: hex(0x1C1C1F),
    gradient: None,
    accent_arrows: false,
    accent_numpad_enter: true,
};

/// The white AK980 V2: white letters with lavender legends, lavender modifiers, sky-blue accents.
pub const LAVENDER_KEYS: Colorway = Colorway {
    case: hex(0xF4F4F7),
    case_edge: hex(0xDCDBE4),
    alpha: hex(0xFCFCFC),
    alpha_side: hex(0xE2E1EA),
    alpha_legend: hex(0x7466C6),
    modifier: hex(0xA99CDF),
    modifier_side: hex(0x8C7ECF),
    modifier_legend: hex(0xFFFFFF),
    accent: hex(0xB7D4E8),
    accent_side: hex(0x93B8D3),
    accent_legend: hex(0xFFFFFF),
    knob: hex(0xF2F2F5),
    gradient: None,
    accent_arrows: false,
    accent_numpad_enter: true,
};

/// The black AK980 with white letters, black modifiers and mint Esc, Enter and space bar.
pub const MINT_KEYS: Colorway = Colorway {
    case: hex(0x1D1E20),
    case_edge: hex(0x34363A),
    alpha: hex(0xF1F1EE),
    alpha_side: hex(0xCFCFCB),
    alpha_legend: hex(0x1B1B1D),
    modifier: hex(0x2B2C2F),
    modifier_side: hex(0x1F2022),
    modifier_legend: hex(0xEDEDEA),
    accent: hex(0x93D3B8),
    accent_side: hex(0x73B89B),
    accent_legend: hex(0xFFFFFF),
    knob: hex(0x202123),
    gradient: None,
    accent_arrows: false,
    accent_numpad_enter: false,
};

/// The black AK980 whose caps fade from black at the top through grey to pink at the bottom.
pub const DUSK_KEYS: Colorway = Colorway {
    case: hex(0x1A191C),
    case_edge: hex(0x33303A),
    alpha: hex(0x6F6878),
    alpha_side: hex(0x564F5E),
    alpha_legend: hex(0x2E2A33),
    modifier: hex(0x6F6878),
    modifier_side: hex(0x564F5E),
    modifier_legend: hex(0x2E2A33),
    accent: hex(0xF3BAC4),
    accent_side: hex(0xD99AA6),
    accent_legend: hex(0xC98E9A),
    knob: hex(0x1E1C20),
    gradient: Some([hex(0x2B292E), hex(0x766E7E), hex(0xF5BCC6)]),
    accent_arrows: false,
    accent_numpad_enter: true,
};

/// The white AK980 with white letters, light blue-grey modifiers and dark slate Esc, Enter, space
/// bar, arrows and numpad Enter.
pub const FROST_KEYS: Colorway = Colorway {
    case: hex(0xF3F4F6),
    case_edge: hex(0xD8DCE2),
    alpha: hex(0xFCFCFC),
    alpha_side: hex(0xE1E4E9),
    alpha_legend: hex(0x2B2E36),
    modifier: hex(0xCADCE8),
    modifier_side: hex(0xA9C2D3),
    modifier_legend: hex(0x2B2E36),
    accent: hex(0x4B5160),
    accent_side: hex(0x383D49),
    accent_legend: hex(0xF4F6F8),
    knob: hex(0xF0F1F3),
    gradient: None,
    accent_arrows: true,
    accent_numpad_enter: true,
};

pub const GRAPHITE: Roles = Roles {
    name: "graphite",
    dark: true,
    crust: hex(0x0F1012),
    mantle: hex(0x15161A),
    base: hex(0x1B1C20),
    surface0: hex(0x24262B),
    surface1: hex(0x2E3036),
    surface2: hex(0x3A3D44),
    overlay0: hex(0x555860),
    overlay1: hex(0x7A7D84),
    subtext0: hex(0xA6A8AD),
    subtext1: hex(0xC2C3C5),
    text: hex(0xE2E2DE),
    accent: hex(0xF2CF2E),
    on_accent: hex(0x1B1C20),
    accent_mark: hex(0xF2CF2E),
    second: hex(0x7B7C7F),
    success: hex(0x8FCF7A),
    warning: hex(0xF0A35A),
    danger: hex(0xF07167),
    keyboard: GRAPHITE_KEYS,
    screen: true,
};

pub const LAVENDER: Roles = Roles {
    name: "lavender",
    dark: false,
    crust: hex(0xE6E3F1),
    mantle: hex(0xEEECF6),
    base: hex(0xF7F6FB),
    surface0: hex(0xFFFFFF),
    surface1: hex(0xEFECF9),
    surface2: hex(0xE2DDF4),
    overlay0: hex(0xC8C1E4),
    overlay1: hex(0x837AB3),
    subtext0: hex(0x635B8C),
    subtext1: hex(0x524A7A),
    text: hex(0x2C2847),
    accent: hex(0x6F5CC9),
    on_accent: hex(0xF7F6FB),
    accent_mark: hex(0x6F5CC9),
    second: hex(0xA9CBE3),
    success: hex(0x2E8B57),
    warning: hex(0xA86200),
    danger: hex(0xC4364C),
    keyboard: LAVENDER_KEYS,
    screen: true,
};

pub const MINT: Roles = Roles {
    name: "mint",
    dark: true,
    crust: hex(0x0E0F10),
    mantle: hex(0x141517),
    base: hex(0x191B1D),
    surface0: hex(0x222427),
    surface1: hex(0x2C2F33),
    surface2: hex(0x383C41),
    overlay0: hex(0x50555B),
    overlay1: hex(0x7C8288),
    subtext0: hex(0xA9AEB2),
    subtext1: hex(0xC4C8CB),
    text: hex(0xE8EAE8),
    accent: hex(0x8FD3B6),
    on_accent: hex(0x191B1D),
    accent_mark: hex(0x8FD3B6),
    second: hex(0xF1F1EE),
    success: hex(0x8FCF7A),
    warning: hex(0xF0A35A),
    danger: hex(0xF07167),
    keyboard: MINT_KEYS,
    screen: true,
};

pub const DUSK: Roles = Roles {
    name: "dusk",
    dark: true,
    crust: hex(0x121014),
    mantle: hex(0x18151A),
    base: hex(0x1E1A20),
    surface0: hex(0x28232B),
    surface1: hex(0x322C36),
    surface2: hex(0x3E3743),
    overlay0: hex(0x59505F),
    overlay1: hex(0x86798C),
    subtext0: hex(0xB3A6B5),
    subtext1: hex(0xCBBFCB),
    text: hex(0xF0E6EB),
    accent: hex(0xF2A9B8),
    on_accent: hex(0x1E1A20),
    accent_mark: hex(0xF2A9B8),
    second: hex(0x766E7E),
    success: hex(0x9AD08A),
    warning: hex(0xF2B266),
    danger: hex(0xF47A7A),
    keyboard: DUSK_KEYS,
    screen: true,
};

pub const FROST: Roles = Roles {
    name: "frost",
    dark: false,
    crust: hex(0xE2E8EE),
    mantle: hex(0xECF0F4),
    base: hex(0xF5F7FA),
    surface0: hex(0xFFFFFF),
    surface1: hex(0xEDF2F6),
    surface2: hex(0xDFE7EE),
    overlay0: hex(0xB7C4CF),
    overlay1: hex(0x6E7C89),
    subtext0: hex(0x4D5966),
    subtext1: hex(0x3D4854),
    text: hex(0x222932),
    accent: hex(0x4A5363),
    on_accent: hex(0xF5F7FA),
    accent_mark: hex(0x4A5363),
    second: hex(0xCADCE8),
    success: hex(0x2E7D4F),
    warning: hex(0x9A5B00),
    danger: hex(0xC0392B),
    keyboard: FROST_KEYS,
    screen: true,
};

/// A Catppuccin flavour: the 14 accents in `ACCENTS` order, then text, subtext1, subtext0,
/// overlay2, overlay1, overlay0, surface2, surface1, surface0, base, mantle and crust.
pub struct Flavour {
    pub id: &'static str,
    pub dark: bool,
    pub colors: [u32; 26],
}

/// Catppuccin's accents, in its order; the names are English and translated where shown.
pub const ACCENTS: [(&str, &str); 14] = [
    ("rosewater", "Rosewater"),
    ("flamingo", "Flamingo"),
    ("pink", "Pink"),
    ("mauve", "Mauve"),
    ("red", "Red"),
    ("maroon", "Maroon"),
    ("peach", "Peach"),
    ("yellow", "Yellow"),
    ("green", "Green"),
    ("teal", "Teal"),
    ("sky", "Sky"),
    ("sapphire", "Sapphire"),
    ("blue", "Blue"),
    ("lavender", "Lavender"),
];

#[rustfmt::skip]
pub const FLAVOURS: [Flavour; 4] = [
    Flavour { id: "latte", dark: false, colors: [
        0xdc8a78, 0xdd7878, 0xea76cb, 0x8839ef, 0xd20f39, 0xe64553, 0xfe640b, 0xdf8e1d, 0x40a02b, 0x179299,
        0x04a5e5, 0x209fb5, 0x1e66f5, 0x7287fd, 0x4c4f69, 0x5c5f77, 0x6c6f85, 0x7c7f93, 0x8c8fa1, 0x9ca0b0,
        0xacb0be, 0xbcc0cc, 0xccd0da, 0xeff1f5, 0xe6e9ef, 0xdce0e8] },
    Flavour { id: "frappe", dark: true, colors: [
        0xf2d5cf, 0xeebebe, 0xf4b8e4, 0xca9ee6, 0xe78284, 0xea999c, 0xef9f76, 0xe5c890, 0xa6d189, 0x81c8be,
        0x99d1db, 0x85c1dc, 0x8caaee, 0xbabbf1, 0xc6d0f5, 0xb5bfe2, 0xa5adce, 0x949cbb, 0x838ba7, 0x737994,
        0x626880, 0x51576d, 0x414559, 0x303446, 0x292c3c, 0x232634] },
    Flavour { id: "macchiato", dark: true, colors: [
        0xf4dbd6, 0xf0c6c6, 0xf5bde6, 0xc6a0f6, 0xed8796, 0xee99a0, 0xf5a97f, 0xeed49f, 0xa6da95, 0x8bd5ca,
        0x91d7e3, 0x7dc4e4, 0x8aadf4, 0xb7bdf8, 0xcad3f5, 0xb8c0e0, 0xa5adcb, 0x939ab7, 0x8087a2, 0x6e738d,
        0x5b6078, 0x494d64, 0x363a4f, 0x24273a, 0x1e2030, 0x181926] },
    Flavour { id: "mocha", dark: true, colors: [
        0xf5e0dc, 0xf2cdcd, 0xf5c2e7, 0xcba6f7, 0xf38ba8, 0xeba0ac, 0xfab387, 0xf9e2af, 0xa6e3a1, 0x94e2d5,
        0x89dceb, 0x74c7ec, 0x89b4fa, 0xb4befe, 0xcdd6f4, 0xbac2de, 0xa6adc8, 0x9399b2, 0x7f849c, 0x6c7086,
        0x585b70, 0x45475a, 0x313244, 0x1e1e2e, 0x181825, 0x11111b] },
];

/// The roles of a Catppuccin flavour with one of its accents.
pub(super) fn catppuccin(f: &Flavour, accent: &str) -> Roles {
    let c = |i: usize| hex(f.colors[i]);
    let (text, overlay0, surface0, base, mantle, crust) =
        (c(14), c(19), c(22), c(23), c(24), c(25));
    let mut r = Roles {
        name: f.id,
        dark: f.dark,
        crust,
        mantle,
        base,
        // Raised things as in Catppuccin, with the controls half a step between surface0 and surface1
        surface0,
        surface1: mix(surface0, c(21), 0.5),
        surface2: c(21),
        overlay0: c(20),
        overlay1: c(17),
        subtext0: c(16),
        subtext1: c(15),
        text,
        accent: c(ACCENTS.iter().position(|(id, _)| *id == accent).unwrap_or(3)),
        on_accent: base,
        accent_mark: base,
        second: c(13),
        success: c(8),
        warning: c(6),
        danger: c(4),
        keyboard: if f.dark { GRAPHITE_KEYS } else { LAVENDER_KEYS },
        screen: true,
    };
    if !f.dark {
        // Latte: cards brighter than the page, as in Lavender; Latte's own surfaces become the controls
        (r.mantle, r.base, r.surface0, r.surface1, r.surface2, r.overlay0) =
            (crust, mantle, base, crust, surface0, overlay0);
    }
    // Moved towards the text colour only as far as WCAG AA asks: 4.5:1 for text, 3:1 for marks
    let grounds = [r.base, r.mantle, r.surface0, r.surface1];
    r.subtext1 = readable(r.subtext1, text, &grounds, 4.5);
    r.subtext0 = readable(r.subtext0, text, &grounds, 4.5);
    r.overlay1 = readable(r.overlay1, text, &grounds, 3.0);
    for status in [&mut r.success, &mut r.warning, &mut r.danger] {
        *status = readable(*status, text, &[r.surface0], 3.0);
    }
    // A fill keeps the palette's accent and takes `base` (Catppuccin's text on accents) or, when
    // that is too faint, the darkest or lightest text that reads at 4.5:1; only if neither does is
    // the fill itself moved, away from `base`. Shading towards black or white keeps the hue.
    let (dark_end, light_end) = (Color::BLACK, Color::WHITE);
    let away = if f.dark { light_end } else { dark_end };
    let other = readable(text, if f.dark { light_end } else { dark_end }, &[r.accent], 4.5);
    if contrast(r.base, r.accent) >= 4.5 {
        r.on_accent = r.base;
    } else if contrast(other, r.accent) >= 4.5 {
        r.on_accent = other;
    } else {
        r.accent = readable(r.accent, away, &[r.base], 4.5);
        r.on_accent = r.base;
    }
    // Thin marks on the page need 3:1 against every ground they sit on
    r.accent_mark = readable(
        c(ACCENTS.iter().position(|(id, _)| *id == accent).unwrap_or(3)),
        if f.dark { light_end } else { dark_end },
        &[r.base, r.mantle, r.surface0],
        3.0,
    );
    r
}
