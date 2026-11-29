//! Lighting effects computed on the PC and streamed to the keyboard in real time.
//!
//! Every effect works on the keys' positions from layout.json (normalised to 0..1, y grows towards
//! the space bar) and returns one RGB colour per key as floats in 0..1. The same code drives the
//! keyboard and the preview in the app, so the preview is exact.

use std::f32::consts::TAU;

mod color;
mod kinds;
mod params;

pub use color::{Rgbf, hsv, mix, palette};
pub use kinds::{Effect, create};
pub use params::{DIRECTION_CHOICES, PALETTE_CHOICES, Param, ParamKind, ParamValue, value};

use color::scale;
use params::{
    BAR_CHOICES, FIRE_PALETTES, ROW_CHOICES, SOURCE_CHOICES, STYLE_CHOICES, choice, color, range,
    toggle,
};

/// A PC effect as the window and the command line show it: its names, its settings and what it
/// reads.
pub struct EffectInfo {
    pub id: &'static str,
    /// English; translate with `tr`.
    pub name: &'static str,
    pub description: &'static str,
    pub params: &'static [Param],
    pub needs_keys: bool,
    pub needs_audio: bool,
    /// Reads the processor's load, the memory in use and the processor's temperature.
    pub needs_system: bool,
}

pub const EFFECTS: [EffectInfo; 10] = [
    EffectInfo {
        id: "wave",
        name: "Rainbow wave",
        description: "A rainbow that flows across the keys.",
        params: &[
            choice("direction", "Direction", "right", DIRECTION_CHOICES),
            range("centre_x", "Centre, from the left", 50, 0, 100).when("direction", "circle"),
            range("centre_y", "Centre, from the top", 50, 0, 100).when("direction", "circle"),
            range("speed", "Speed", 40, 0, 100),
            range("size", "Wave length", 100, 20, 300),
            range("saturation", "Saturation", 100, 0, 100),
        ],
        needs_keys: false,
        needs_audio: false,
        needs_system: false,
    },
    EffectInfo {
        id: "drift",
        name: "Colour drift",
        description: "Two colours slowly flowing into each other.",
        params: &[
            color("a", "First colour", [255, 143, 31]),
            color("b", "Second colour", [40, 90, 255]),
            choice("direction", "Direction", "diagonal", DIRECTION_CHOICES),
            range("centre_x", "Centre, from the left", 50, 0, 100).when("direction", "circle"),
            range("centre_y", "Centre, from the top", 50, 0, 100).when("direction", "circle"),
            range("speed", "Speed", 25, 0, 100),
            range("size", "Wave length", 120, 20, 300),
        ],
        needs_keys: false,
        needs_audio: false,
        needs_system: false,
    },
    EffectInfo {
        id: "breath",
        name: "Breathing",
        description: "The whole keyboard fades in and out.",
        params: &[
            color("a", "Colour", [255, 143, 31]),
            toggle("alternate", "Alternate with a second colour", false),
            color("b", "Second colour", [40, 90, 255]),
            range("speed", "Speed", 30, 0, 100),
            range("floor", "Lowest brightness", 5, 0, 60),
        ],
        needs_keys: false,
        needs_audio: false,
        needs_system: false,
    },
    EffectInfo {
        id: "starlight",
        name: "Starlight",
        description: "Keys light up at random and slowly fade out.",
        params: &[
            color("background", "Background", [6, 8, 24]),
            toggle("random_hue", "Random colours", true),
            color("star", "Star colour", [255, 220, 150]),
            range("density", "Density", 35, 0, 100),
            range("fade", "Fade time", 45, 0, 100),
        ],
        needs_keys: false,
        needs_audio: false,
        needs_system: false,
    },
    EffectInfo {
        id: "reactive",
        name: "Reactive",
        description: "Keys respond to typing: the pressed key, a ripple or a cross lights up.",
        params: &[
            choice("style", "Style", "ripple", STYLE_CHOICES),
            color("idle", "Idle colour", [12, 14, 22]),
            toggle("rainbow", "Rainbow", true),
            color("press", "Press colour", [255, 143, 31]),
            range("fade", "Fade time", 40, 0, 100),
            range("speed", "Ripple speed", 50, 0, 100),
        ],
        needs_keys: true,
        needs_audio: false,
        needs_system: false,
    },
    EffectInfo {
        id: "fire",
        name: "Fire",
        description: "Flames rising from the space bar.",
        params: &[
            choice("palette", "Colours", "fire", FIRE_PALETTES),
            range("height", "Flame height", 55, 0, 100),
            range("speed", "Speed", 45, 0, 100),
        ],
        needs_keys: false,
        needs_audio: false,
        needs_system: false,
    },
    EffectInfo {
        id: "spectrum",
        name: "Music: spectrum",
        description: "An audio spectrum analyser across the keyboard, from what is playing on the PC.",
        params: &[
            choice("palette", "Colours", "rainbow", PALETTE_CHOICES),
            choice("style", "Style", "bars", BAR_CHOICES),
            range("sensitivity", "Sensitivity", 55, 0, 100),
        ],
        needs_keys: false,
        needs_audio: true,
        needs_system: false,
    },
    EffectInfo {
        id: "pulse",
        name: "Music: pulse",
        description: "The keyboard breathes with the loudness of the music.",
        params: &[
            color("a", "Quiet colour", [40, 10, 120]),
            color("b", "Loud colour", [255, 143, 31]),
            range("sensitivity", "Sensitivity", 55, 0, 100),
            toggle("from_centre", "Spread from the centre", true),
            range("centre_x", "Centre, from the left", 50, 0, 100).when("from_centre", "true"),
            range("centre_y", "Centre, from the top", 55, 0, 100).when("from_centre", "true"),
        ],
        needs_keys: false,
        needs_audio: true,
        needs_system: false,
    },
    EffectInfo {
        id: "monitor",
        name: "System monitor",
        description: "The processor's load, the memory in use or the processor's temperature as a bar on a row of keys: the longer and the redder, the higher.",
        params: &[
            choice("source", "Shows", "cpu", SOURCE_CHOICES),
            choice("row", "Where", "numbers", ROW_CHOICES),
            color("low", "Low", [40, 200, 90]),
            color("high", "High", [255, 50, 30]),
            color("background", "Other keys", [10, 12, 20]),
        ],
        needs_keys: false,
        needs_audio: false,
        needs_system: true,
    },
    EffectInfo {
        id: "heatmap",
        name: "Typing heat map",
        description: "Keys glow by how often you press them: the ones you use most burn brightest.",
        params: &[
            choice("palette", "Colours", "fire", FIRE_PALETTES),
            range("memory", "Remembers, minutes", 10, 1, 120),
            color("background", "Unused keys", [6, 6, 14]),
        ],
        needs_keys: true,
        needs_audio: false,
        needs_system: false,
    },
];

/// How the keys call for attention when a reminder comes.
pub const ATTENTION: [(&str, &str); 5] = [
    ("flash", "Flash"),
    ("pulse", "Pulse"),
    ("sweep", "Sweep across"),
    ("alternate", "Left and right in turn"),
    ("rainbow", "Rainbow flash"),
];

/// The keyboard calling for attention `t` seconds in, for keys at `pos`; everything else waits.
pub fn attention(effect: &str, color: [u8; 3], t: f32, pos: &[[f32; 2]]) -> Vec<Rgbf> {
    let c = color.map(|v| v as f32 / 255.0);
    // Twice a second on and off, the strongest call
    let blink = if (t * 2.0).fract() < 0.5 { 1.0 } else { 0.0 };
    pos.iter()
        .map(|[x, _]| match effect {
            "pulse" => scale(c, 0.5 - 0.5 * (t * TAU * 1.2).cos()),
            "sweep" => {
                // A band running from left to right and back, about a second each way
                let p = (t / 1.1) % 2.0;
                let head = if p < 1.0 { p } else { 2.0 - p };
                scale(c, (1.0 - (x - head).abs() / 0.18).max(0.0))
            }
            "alternate" => {
                let left_lit = ((t * 2.5) as u32).is_multiple_of(2);
                if (*x < 0.5) == left_lit { c } else { [0.0; 3] }
            }
            "rainbow" => scale(hsv(((t * 2.0).floor() * 0.13) % 1.0, 1.0, 1.0), blink),
            _ => scale(c, blink),
        })
        .collect()
}

pub fn info(id: &str) -> Option<&'static EffectInfo> {
    EFFECTS.iter().find(|e| e.id == id)
}

/// What the effects react to.
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    /// Rows (into the key arrays) pressed since the last frame.
    pub presses: Vec<usize>,
    /// Audio spectrum, 0..1 per band.
    pub bands: Vec<f32>,
    /// Overall loudness 0..1.
    pub level: f32,
    pub beat: bool,
    /// Processor load, memory in use and the processor's temperature on a 35–95 °C scale, 0..1 each.
    pub system: [f32; 3],
}

/// The keyboard's height over its width. Key positions run 0..1 both ways, so a step down is this
/// much shorter than the same step across; distances and directions scale y by it.
const ASPECT: f32 = 0.36;

/// Where a key is along the direction of a wave; "circle" measures from `centre`.
fn projection(direction: &str, p: [f32; 2], centre: [f32; 2]) -> f32 {
    let [x, y] = p;
    match direction {
        "left" => 1.0 - x,
        "down" => y * ASPECT,
        "up" => (1.0 - y) * ASPECT,
        "diagonal" => (x + y * ASPECT) / (1.0 + ASPECT),
        "circle" => (x - centre[0]).hypot((y - centre[1]) * ASPECT) * 2.0,
        _ => x,
    }
}

/// Packs per-key colours into the 512-byte real-time table (`[index R G B]` × 128).
pub fn to_bytes(colors: &[Rgbf], leds: &[u8], brightness: f32) -> [u8; 512] {
    let mut table = [0u8; 512];
    for (c, &idx) in colors.iter().zip(leds) {
        if (idx as usize) < 128 {
            let i = idx as usize * 4;
            table[i] = idx;
            for k in 0..3 {
                table[i + 1 + k] = (c[k] * brightness * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
    }
    table
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value};

    use super::*;
    use crate::layout::positions;
    use params::Values;

    #[test]
    fn every_effect_renders_in_range() {
        let (leds, pos) = positions();
        for e in &EFFECTS {
            let mut fx = create(e.id, pos, &Map::new());
            let inp = Inputs {
                presses: vec![0, 10],
                bands: vec![0.5; 16],
                level: 0.7,
                beat: true,
                system: [0.5, 0.3, 0.9],
            };
            for frame in 0..30 {
                let colors = fx.render(frame as f32 / 30.0, 1.0 / 30.0, &inp);
                assert_eq!(colors.len(), pos.len(), "{}", e.id);
                assert!(
                    colors.iter().flatten().all(|c| c.is_finite() && (-1e-4..=1.0001).contains(c)),
                    "{}",
                    e.id
                );
            }
            let table = to_bytes(&fx.render(1.0, 0.03, &inp), leds, 1.0);
            assert_eq!(table[4], 1, "{}: Esc has LED index 1", e.id);
        }
    }

    #[test]
    fn waves_spread_from_the_centre_they_are_given() {
        let wave = &EFFECTS[0];
        let mut m = Map::new();
        m.insert("direction".into(), Value::from("circle"));
        assert!(param_shown(wave, "centre_x", &m), "the centre goes with From the centre");
        m.insert("centre_x".into(), Value::from(10));
        m.insert("centre_y".into(), Value::from(90));
        let v = Values::new(wave, &m);
        assert_eq!(v.centre(), [0.1, 0.9]);
        assert_eq!(
            projection("circle", [0.1, 0.9], v.centre()),
            0.0,
            "the centre is where the wave starts"
        );
        m.insert("direction".into(), Value::from("right"));
        assert!(!param_shown(wave, "centre_x", &m), "other directions have no centre");
    }

    #[test]
    fn attention_lights_and_darkens_the_keys() {
        let pos = [[0.1, 0.5], [0.9, 0.5]];
        let lit = |v: Vec<Rgbf>| v.iter().map(|c| c.iter().sum::<f32>() > 0.5).collect::<Vec<_>>();
        assert_eq!(lit(attention("flash", [255, 0, 0], 0.1, &pos)), [true, true]);
        assert_eq!(
            lit(attention("flash", [255, 0, 0], 0.35, &pos)),
            [false, false],
            "twice a second: off after a quarter"
        );
        assert_eq!(lit(attention("alternate", [255, 0, 0], 0.1, &pos)), [true, false]);
        assert_eq!(lit(attention("alternate", [255, 0, 0], 0.5, &pos)), [false, true]);
        assert_eq!(
            lit(attention("sweep", [255, 255, 255], 0.11, &pos)),
            [true, false],
            "the band starts on the left"
        );
    }

    fn param_shown(info: &EffectInfo, id: &str, values: &Map<String, Value>) -> bool {
        info.params.iter().find(|p| p.id == id).unwrap().shown(values, info)
    }
}
