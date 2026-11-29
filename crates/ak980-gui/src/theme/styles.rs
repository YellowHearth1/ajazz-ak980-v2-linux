//! The style of every widget, from the colour roles of the active theme and the sizes in `theme`.

use iced::widget::{
    button, checkbox, container, overlay, pick_list, progress_bar, scrollable, slider, text_input,
    toggler,
};
use iced::{Border, Color, Shadow, Theme, Vector};

use super::{RADIUS, RADIUS_SMALL, alpha, mix, readable, roles, stage_ground};

fn border(color: Color, width: f32, radius: f32) -> Border {
    Border { color, width, radius: radius.into() }
}

// ---------------------------------------------------------------- containers

/// The sidebar: the outermost ground, like the keyboard's case around the keys.
pub fn sidebar(_: &Theme) -> container::Style {
    let r = roles();
    container::Style {
        background: Some(r.mantle.into()),
        text_color: Some(r.text),
        ..Default::default()
    }
}

/// A group of settings: a raised card with a hairline.
pub fn card(_: &Theme) -> container::Style {
    let r = roles();
    container::Style {
        background: Some(r.surface0.into()),
        border: border(alpha(r.overlay0, if r.dark { 0.45 } else { 0.7 }), 1.0, RADIUS),
        text_color: Some(r.text),
        ..Default::default()
    }
}

/// The stage the keyboard drawing sits on, set off from the case whatever the colourway.
pub fn stage(_: &Theme) -> container::Style {
    let r = roles();
    container::Style {
        background: Some(stage_ground(&r).into()),
        border: border(alpha(r.overlay0, 0.35), 1.0, RADIUS),
        ..Default::default()
    }
}

/// A persistent notice above a page: no access, cable needed.
pub fn banner(_: &Theme) -> container::Style {
    let r = roles();
    container::Style {
        background: Some(mix(r.surface0, r.warning, if r.dark { 0.16 } else { 0.12 }).into()),
        border: border(alpha(r.warning, 0.45), 1.0, RADIUS),
        text_color: Some(r.text),
        ..Default::default()
    }
}

pub fn toast(error: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        let r = roles();
        let edge = if error { r.danger } else { r.overlay1 };
        container::Style {
            background: Some(r.surface2.into()),
            border: border(edge, 1.0, RADIUS),
            text_color: Some(r.text),
            shadow: Shadow {
                color: alpha(Color::BLACK, 0.25),
                offset: Vector::new(0.0, 4.0),
                blur_radius: 16.0,
            },
            ..Default::default()
        }
    }
}

/// A hairline between rows of a card.
pub fn rule_line(_: &Theme) -> container::Style {
    let r = roles();
    container::Style {
        background: Some(alpha(r.overlay0, if r.dark { 0.4 } else { 0.55 }).into()),
        ..Default::default()
    }
}

/// A colour swatch with a thin edge so that it shows on its own colour too.
pub fn swatch(color: Color, selected: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        let r = roles();
        container::Style {
            background: Some(color.into()),
            border: if selected {
                border(r.text, 2.0, RADIUS_SMALL)
            } else {
                border(alpha(r.overlay1, 0.6), 1.0, RADIUS_SMALL)
            },
            ..Default::default()
        }
    }
}

// ---------------------------------------------------------------- buttons

fn button_base(bg: Option<Color>, text: Color, edge: Option<Color>) -> button::Style {
    button::Style {
        background: bg.map(Into::into),
        text_color: text,
        border: border(
            edge.unwrap_or(Color::TRANSPARENT),
            if edge.is_some() { 1.0 } else { 0.0 },
            RADIUS_SMALL,
        ),
        ..Default::default()
    }
}

/// The one action of a view: filled with the accent.
pub fn primary(_: &Theme, status: button::Status) -> button::Style {
    let r = roles();
    let bg = match status {
        button::Status::Hovered => mix(r.accent, r.text, 0.12),
        button::Status::Pressed => mix(r.accent, r.base, 0.15),
        button::Status::Disabled => alpha(r.accent, 0.35),
        button::Status::Active => r.accent,
    };
    button_base(
        Some(bg),
        if status == button::Status::Disabled { alpha(r.on_accent, 0.7) } else { r.on_accent },
        None,
    )
}

/// Everything else that is a button.
pub fn secondary(_: &Theme, status: button::Status) -> button::Style {
    let r = roles();
    let bg = match status {
        button::Status::Hovered => r.surface2,
        button::Status::Pressed => mix(r.surface2, r.overlay0, 0.5),
        _ => r.surface1,
    };
    let text = if status == button::Status::Disabled { r.overlay1 } else { r.text };
    button_base(Some(bg), text, Some(alpha(r.overlay0, 0.5)))
}

/// Destructive actions.
pub fn danger(_: &Theme, status: button::Status) -> button::Style {
    let r = roles();
    let bg = match status {
        button::Status::Hovered => mix(r.surface1, r.danger, 0.25),
        button::Status::Pressed => mix(r.surface1, r.danger, 0.35),
        _ => r.surface1,
    };
    button_base(
        Some(bg),
        if status == button::Status::Disabled { r.overlay1 } else { r.danger },
        Some(alpha(r.danger, 0.5)),
    )
}

/// Text-like buttons in lists and toolbars.
pub fn flat(_: &Theme, status: button::Status) -> button::Style {
    let r = roles();
    let bg = match status {
        button::Status::Hovered => Some(r.surface1),
        button::Status::Pressed => Some(r.surface2),
        _ => None,
    };
    button_base(bg, if status == button::Status::Disabled { r.overlay1 } else { r.text }, None)
}

/// A row in a list that can be selected (pages in the sidebar, macros, history).
pub fn list_item(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let r = roles();
        let tint = mix(r.mantle, r.accent, if r.dark { 0.16 } else { 0.14 });
        let bg = match (selected, status) {
            (true, _) => Some(tint),
            (false, button::Status::Hovered) => Some(r.surface1),
            (false, button::Status::Pressed) => Some(r.surface2),
            _ => None,
        };
        let text = if selected {
            let start = if r.dark { r.accent_mark } else { mix(r.accent_mark, r.text, 0.35) };
            readable(start, r.text, &[tint], 4.5)
        } else {
            r.text
        };
        button_base(bg, text, None)
    }
}

/// One option of a segmented choice (Firmware | PC, base layer | Fn layer).
pub fn segment(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let r = roles();
        let bg = if selected {
            r.surface0
        } else {
            match status {
                button::Status::Hovered => mix(r.surface1, r.surface2, 0.5),
                _ => r.surface1,
            }
        };
        let edge = if selected { alpha(r.overlay0, 0.8) } else { Color::TRANSPARENT };
        button_base(Some(bg), if selected { r.text } else { r.subtext1 }, Some(edge))
    }
}

// ---------------------------------------------------------------- inputs

pub fn input(_: &Theme, status: text_input::Status) -> text_input::Style {
    let r = roles();
    let edge = match status {
        text_input::Status::Focused { .. } => r.accent_mark,
        text_input::Status::Hovered => r.overlay1,
        _ => alpha(r.overlay0, 0.9),
    };
    text_input::Style {
        background: (if status == text_input::Status::Disabled { r.surface0 } else { r.base })
            .into(),
        border: border(edge, 1.0, RADIUS_SMALL),
        icon: r.subtext0,
        placeholder: r.overlay1,
        value: r.text,
        selection: alpha(r.accent, 0.35),
    }
}

pub fn pick(_: &Theme, status: pick_list::Status) -> pick_list::Style {
    let r = roles();
    let edge = match status {
        pick_list::Status::Opened { .. } => r.accent_mark,
        pick_list::Status::Hovered => r.overlay1,
        _ => alpha(r.overlay0, 0.9),
    };
    pick_list::Style {
        text_color: r.text,
        placeholder_color: r.overlay1,
        handle_color: r.subtext0,
        background: r.surface1.into(),
        border: border(edge, 1.0, RADIUS_SMALL),
    }
}

pub fn menu(_: &Theme) -> overlay::menu::Style {
    let r = roles();
    overlay::menu::Style {
        background: r.surface1.into(),
        border: border(alpha(r.overlay0, 0.9), 1.0, RADIUS_SMALL),
        text_color: r.text,
        selected_text_color: r.on_accent,
        selected_background: r.accent.into(),
        shadow: Shadow {
            color: alpha(Color::BLACK, 0.25),
            offset: Vector::new(0.0, 4.0),
            blur_radius: 12.0,
        },
    }
}

pub fn slider_style(_: &Theme, status: slider::Status) -> slider::Style {
    let r = roles();
    let handle = match status {
        slider::Status::Hovered | slider::Status::Dragged => mix(r.accent_mark, r.text, 0.1),
        _ => r.accent_mark,
    };
    slider::Style {
        rail: slider::Rail {
            backgrounds: (r.accent_mark.into(), r.surface2.into()),
            width: 4.0,
            border: border(Color::TRANSPARENT, 0.0, 2.0),
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: 8.0 },
            background: handle.into(),
            border_width: 2.0,
            border_color: r.surface0,
        },
    }
}

pub fn switch(_: &Theme, status: toggler::Status) -> toggler::Style {
    let r = roles();
    let on = matches!(
        status,
        toggler::Status::Active { is_toggled: true }
            | toggler::Status::Hovered { is_toggled: true }
    );
    let hovered = matches!(status, toggler::Status::Hovered { .. });
    toggler::Style {
        background: (if on {
            r.accent_mark
        } else if hovered {
            r.overlay0
        } else {
            r.surface2
        })
        .into(),
        background_border_width: 0.0,
        background_border_color: Color::TRANSPARENT,
        foreground: (if on { r.base } else { r.subtext1 }).into(),
        foreground_border_width: 0.0,
        foreground_border_color: Color::TRANSPARENT,
        text_color: None,
        border_radius: None,
        padding_ratio: 0.1,
    }
}

pub fn check(_: &Theme, status: checkbox::Status) -> checkbox::Style {
    let r = roles();
    let checked = match status {
        checkbox::Status::Active { is_checked }
        | checkbox::Status::Hovered { is_checked }
        | checkbox::Status::Disabled { is_checked } => is_checked,
    };
    checkbox::Style {
        background: (if checked { r.accent_mark } else { r.base }).into(),
        icon_color: r.base,
        border: border(if checked { r.accent_mark } else { r.overlay1 }, 1.0, 4.0),
        text_color: Some(r.text),
    }
}

pub fn scroll(_: &Theme, status: scrollable::Status) -> scrollable::Style {
    let r = roles();
    let active = !matches!(status, scrollable::Status::Active { .. });
    let rail = scrollable::Rail {
        background: None,
        border: border(Color::TRANSPARENT, 0.0, 4.0),
        scroller: scrollable::Scroller {
            background: (if active { r.overlay1 } else { alpha(r.overlay0, 0.8) }).into(),
            border: border(Color::TRANSPARENT, 0.0, 4.0),
        },
    };
    scrollable::Style {
        container: container::Style::default(),
        vertical_rail: rail,
        horizontal_rail: rail,
        gap: None,
        auto_scroll: scrollable::default(&Theme::Dark, status).auto_scroll,
    }
}

pub fn progress(_: &Theme) -> progress_bar::Style {
    let r = roles();
    progress_bar::Style {
        background: r.surface2.into(),
        bar: r.accent_mark.into(),
        border: border(Color::TRANSPARENT, 0.0, 3.0),
    }
}
