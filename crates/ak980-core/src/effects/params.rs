//! The settings of the PC effects: their kinds, defaults and choices, and reading the values a
//! profile stores for them.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::EffectInfo;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamKind {
    Color([u8; 3]),
    Range { default: i32, lo: i32, hi: i32 },
    Choice { default: &'static str, choices: &'static [(&'static str, &'static str)] },
    Toggle(bool),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Param {
    pub id: &'static str,
    /// English; translate with `tr`.
    pub label: &'static str,
    pub kind: ParamKind,
    /// Shown only while another setting has this value (`id`, value; "true" for a toggle).
    pub when: Option<(&'static str, &'static str)>,
}

impl Param {
    pub(super) const fn when(self, id: &'static str, value: &'static str) -> Self {
        Self { when: Some((id, value)), ..self }
    }

    /// Whether this setting applies with `values`; the window hides the others.
    pub fn shown(&self, values: &Map<String, Value>, info: &EffectInfo) -> bool {
        let Some((id, wanted)) = self.when else { return true };
        let Some(other) = info.params.iter().find(|p| p.id == id) else { return true };
        match value(other, values) {
            ParamValue::Text(t) => t == wanted,
            ParamValue::Bool(b) => b.to_string() == wanted,
            _ => true,
        }
    }
}

pub(super) const fn color(id: &'static str, label: &'static str, c: [u8; 3]) -> Param {
    Param { id, label, kind: ParamKind::Color(c), when: None }
}

pub(super) const fn range(
    id: &'static str,
    label: &'static str,
    default: i32,
    lo: i32,
    hi: i32,
) -> Param {
    Param { id, label, kind: ParamKind::Range { default, lo, hi }, when: None }
}

pub(super) const fn choice(
    id: &'static str,
    label: &'static str,
    default: &'static str,
    choices: &'static [(&'static str, &'static str)],
) -> Param {
    Param { id, label, kind: ParamKind::Choice { default, choices }, when: None }
}

pub(super) const fn toggle(id: &'static str, label: &'static str, default: bool) -> Param {
    Param { id, label, kind: ParamKind::Toggle(default), when: None }
}

pub const DIRECTION_CHOICES: &[(&str, &str)] = &[
    ("right", "To the right"),
    ("left", "To the left"),
    ("down", "Downwards"),
    ("up", "Upwards"),
    ("diagonal", "Diagonal"),
    ("circle", "From the centre"),
];

pub const PALETTE_CHOICES: &[(&str, &str)] = &[
    ("rainbow", "Rainbow"),
    ("fire", "Fire"),
    ("ice", "Ice"),
    ("amber", "Amber"),
    ("toxic", "Toxic"),
];

pub(super) const FIRE_PALETTES: &[(&str, &str)] =
    &[("fire", "Fire"), ("ice", "Ice"), ("amber", "Amber"), ("toxic", "Toxic")];

pub(super) const STYLE_CHOICES: &[(&str, &str)] =
    &[("key", "Pressed key"), ("ripple", "Ripple"), ("cross", "Cross")];

pub(super) const BAR_CHOICES: &[(&str, &str)] = &[("bars", "Bars"), ("glow", "Glow")];

pub(super) const SOURCE_CHOICES: &[(&str, &str)] = &[
    ("cpu", "Processor load"),
    ("memory", "Memory in use"),
    ("temperature", "Processor temperature"),
];

pub(super) const ROW_CHOICES: &[(&str, &str)] =
    &[("numbers", "Number row"), ("function", "F1–F12"), ("all", "Whole keyboard")];

/// A setting's value, resolved against its default.
#[derive(Clone, Debug, PartialEq)]
pub enum ParamValue {
    Color([u8; 3]),
    Int(i32),
    Text(String),
    Bool(bool),
}

impl ParamValue {
    pub fn to_json(&self) -> Value {
        match self {
            Self::Color(c) => Value::from(c.to_vec()),
            Self::Int(i) => Value::from(*i),
            Self::Text(t) => Value::from(t.clone()),
            Self::Bool(b) => Value::from(*b),
        }
    }
}

/// The value of `param` stored in `values`, or its default when missing or malformed.
pub fn value(param: &Param, values: &Map<String, Value>) -> ParamValue {
    let v = values.get(param.id);
    match param.kind {
        ParamKind::Color(d) => {
            let c = v.and_then(Value::as_array).filter(|a| a.len() == 3).map(|a| {
                let ch = |i: usize| a[i].as_u64().unwrap_or(0).min(255) as u8;
                [ch(0), ch(1), ch(2)]
            });
            ParamValue::Color(c.unwrap_or(d))
        }
        ParamKind::Range { default, lo, hi } => ParamValue::Int(
            v.and_then(Value::as_i64).map(|x| (x as i32).clamp(lo, hi)).unwrap_or(default),
        ),
        ParamKind::Choice { default, choices } => {
            let s = v
                .and_then(Value::as_str)
                .filter(|s| choices.iter().any(|(id, _)| id == s))
                .unwrap_or(default);
            ParamValue::Text(s.to_string())
        }
        ParamKind::Toggle(d) => ParamValue::Bool(v.and_then(Value::as_bool).unwrap_or(d)),
    }
}

pub(super) struct Values(HashMap<&'static str, ParamValue>);

impl Values {
    pub(super) fn new(info: &EffectInfo, values: &Map<String, Value>) -> Self {
        Self(info.params.iter().map(|p| (p.id, value(p, values))).collect())
    }
    pub(super) fn rgb(&self, id: &str) -> [f32; 3] {
        match self.0.get(id) {
            Some(ParamValue::Color(c)) => {
                [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0]
            }
            _ => [0.0; 3],
        }
    }
    pub(super) fn int(&self, id: &str) -> f32 {
        match self.0.get(id) {
            Some(ParamValue::Int(i)) => *i as f32,
            _ => 0.0,
        }
    }
    pub(super) fn text(&self, id: &str) -> &str {
        match self.0.get(id) {
            Some(ParamValue::Text(t)) => t,
            _ => "",
        }
    }
    pub(super) fn flag(&self, id: &str) -> bool {
        matches!(self.0.get(id), Some(ParamValue::Bool(true)))
    }
    /// The point waves start from, as a share of the keyboard's width and height.
    pub(super) fn centre(&self) -> [f32; 2] {
        let share = |id: &str, default: f32| {
            if self.0.contains_key(id) { self.int(id) / 100.0 } else { default }
        };
        [share("centre_x", 0.5), share("centre_y", 0.5)]
    }
}

#[cfg(test)]
mod tests {
    use super::super::EFFECTS;
    use super::*;

    #[test]
    fn values_fall_back_to_defaults() {
        let mut m = Map::new();
        m.insert("speed".into(), Value::from(500));
        m.insert("direction".into(), Value::from("sideways"));
        let wave = &EFFECTS[0];
        let param = |id: &str| wave.params.iter().find(|p| p.id == id).unwrap();
        assert_eq!(value(param("speed"), &m), ParamValue::Int(100));
        assert_eq!(value(param("direction"), &m), ParamValue::Text("right".into()));
    }
}
