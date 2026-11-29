//! Every PC effect: how each one draws its frames from the keys' positions and its inputs.

use std::f32::consts::TAU;

use serde_json::{Map, Value};

use super::color::{Rgbf, hsv, mix, palette, scale};
use super::params::Values;
use super::{ASPECT, EFFECTS, EffectInfo, Inputs, info, projection};

/// A speed setting (0..100) as cycles a second from `lo` to `hi`, with finer steps at the slow end.
fn hz(speed: f32, lo: f32, hi: f32) -> f32 {
    lo + (hi - lo) * (speed.clamp(0.0, 100.0) / 100.0).powf(1.5)
}

/// A small deterministic random generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn next_f32(&mut self) -> f32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        ((self.0.wrapping_mul(0x2545F4914F6CDD1D) >> 40) as f32) / (1u64 << 24) as f32
    }
}

pub trait Effect: Send {
    fn info(&self) -> &'static EffectInfo;
    /// Colours for every key at time `t` (seconds), `dt` after the previous frame.
    fn render(&mut self, t: f32, dt: f32, inp: &Inputs) -> Vec<Rgbf>;
}

struct Base {
    info: &'static EffectInfo,
    pos: Vec<[f32; 2]>,
    v: Values,
}

struct Wave(Base);

struct Drift(Base);

struct Breath(Base);

struct Starlight {
    b: Base,
    energy: Vec<f32>,
    hue: Vec<f32>,
    rng: Rng,
}

struct Reactive {
    b: Base,
    energy: Vec<f32>,
    color: Vec<Rgbf>,
    ripples: Vec<(f32, f32, f32, f32)>,
    hue: f32,
}

struct Fire {
    b: Base,
    grid: Vec<f32>,
}

struct Spectrum(Base);

struct Pulse {
    b: Base,
    smooth: f32,
}

/// `rows`: the key rows of the number row and of F1–F12, left to right.
struct Monitor {
    b: Base,
    rows: [Vec<usize>; 2],
    shown: f32,
}

struct Heatmap {
    b: Base,
    heat: Vec<f32>,
}

impl Effect for Wave {
    fn info(&self) -> &'static EffectInfo {
        self.0.info
    }
    fn render(&mut self, t: f32, _dt: f32, _inp: &Inputs) -> Vec<Rgbf> {
        let v = &self.0.v;
        let cycles = 100.0 / v.int("size").max(20.0);
        let speed = hz(v.int("speed"), 0.03, 1.4);
        let sat = v.int("saturation") / 100.0;
        let centre = v.centre();
        self.0
            .pos
            .iter()
            .map(|p| {
                hsv(projection(v.text("direction"), *p, centre) * cycles - t * speed, sat, 1.0)
            })
            .collect()
    }
}

impl Effect for Drift {
    fn info(&self) -> &'static EffectInfo {
        self.0.info
    }
    fn render(&mut self, t: f32, _dt: f32, _inp: &Inputs) -> Vec<Rgbf> {
        let v = &self.0.v;
        let cycles = 100.0 / v.int("size").max(20.0);
        let speed = hz(v.int("speed"), 0.03, 1.4);
        let (a, b) = (v.rgb("a"), v.rgb("b"));
        self.0
            .pos
            .iter()
            .map(|p| {
                let w = 0.5
                    + 0.5
                        * (TAU
                            * (projection(v.text("direction"), *p, v.centre()) * cycles
                                - t * speed))
                            .cos();
                mix(a, b, w)
            })
            .collect()
    }
}

impl Effect for Breath {
    fn info(&self) -> &'static EffectInfo {
        self.0.info
    }
    fn render(&mut self, t: f32, _dt: f32, _inp: &Inputs) -> Vec<Rgbf> {
        let v = &self.0.v;
        let cycle = t * hz(v.int("speed"), 0.08, 1.2);
        let level = (1.0 - (TAU * cycle).cos()) / 2.0;
        let floor = v.int("floor") / 100.0;
        let level = floor + (1.0 - floor) * level.powf(1.6);
        let c =
            if v.flag("alternate") && (cycle as i64) % 2 == 1 { v.rgb("b") } else { v.rgb("a") };
        vec![scale(c, level); self.0.pos.len()]
    }
}

impl Effect for Starlight {
    fn info(&self) -> &'static EffectInfo {
        self.b.info
    }
    fn render(&mut self, _t: f32, dt: f32, _inp: &Inputs) -> Vec<Rgbf> {
        let v = &self.b.v;
        let rate = 0.02 + v.int("density") / 100.0 * 0.9; // sparks per key per second
        let tau = 0.15 + v.int("fade") / 100.0 * 2.5;
        let decay = (-dt / tau).exp();
        let (bg, star, random) = (v.rgb("background"), v.rgb("star"), v.flag("random_hue"));
        (0..self.b.pos.len())
            .map(|i| {
                if self.rng.next_f32() < rate * dt {
                    self.hue[i] = self.rng.next_f32();
                    self.energy[i] = 1.0;
                }
                self.energy[i] *= decay;
                let s = if random { hsv(self.hue[i], 0.85, 1.0) } else { star };
                mix(bg, s, self.energy[i])
            })
            .collect()
    }
}

impl Reactive {
    fn press_color(&mut self) -> Rgbf {
        if self.b.v.flag("rainbow") {
            self.hue = (self.hue + 0.13) % 1.0;
            hsv(self.hue, 1.0, 1.0)
        } else {
            self.b.v.rgb("press")
        }
    }
}

impl Effect for Reactive {
    fn info(&self) -> &'static EffectInfo {
        self.b.info
    }
    fn render(&mut self, t: f32, dt: f32, inp: &Inputs) -> Vec<Rgbf> {
        let tau = 0.08 + self.b.v.int("fade") / 100.0 * 1.5;
        let style = self.b.v.text("style").to_string();
        let n = self.b.pos.len();
        for &i in inp.presses.iter().filter(|i| **i < n) {
            let c = self.press_color();
            let [xi, yi] = self.b.pos[i];
            match style.as_str() {
                "key" => {
                    self.energy[i] = 1.0;
                    self.color[i] = c;
                }
                "cross" => {
                    for (k, [x, y]) in self.b.pos.iter().enumerate() {
                        if (y - yi).abs() < 0.08 || (x - xi).abs() < 0.03 {
                            self.energy[k] = 1.0;
                            self.color[k] = c;
                        }
                    }
                }
                _ => {
                    let hue = if self.b.v.flag("rainbow") { self.hue } else { -1.0 };
                    self.ripples.push((xi, yi * ASPECT, t, hue));
                }
            }
        }
        let decay = (-dt / tau).exp();
        for e in &mut self.energy {
            *e *= decay;
        }
        let idle = self.b.v.rgb("idle");
        if style == "ripple" {
            let speed = 0.15 + self.b.v.int("speed") / 100.0 * 1.2;
            let press = self.b.v.rgb("press");
            let start = self.ripples.len().saturating_sub(24);
            self.ripples.drain(..start);
            self.ripples.retain(|(_, _, t0, _)| (-(t - t0) / (tau * 1.5)).exp() >= 0.02);
            return self
                .b
                .pos
                .iter()
                .map(|[x, y]| {
                    let mut out = idle;
                    for &(rx, ry, t0, hue) in &self.ripples {
                        let age = t - t0;
                        let life = (-age / (tau * 1.5)).exp();
                        let d = (x - rx).hypot(y * ASPECT - ry);
                        let ring = (-((d - speed * age).powi(2)) / 0.0025).exp() * life;
                        let c = if hue >= 0.0 { hsv(hue, 1.0, 1.0) } else { press };
                        out = mix(out, c, ring);
                    }
                    out
                })
                .collect();
        }
        (0..n).map(|i| mix(idle, self.color[i], self.energy[i])).collect()
    }
}

impl Fire {
    fn noise(&self, u: f32, v: f32) -> f32 {
        let (u0, v0) = (u.floor() as i64, v.floor() as i64);
        let (mut fu, mut fv) = (u - u0 as f32, v - v0 as f32);
        fu = fu * fu * (3.0 - 2.0 * fu);
        fv = fv * fv * (3.0 - 2.0 * fv);
        let g = |a: i64, b: i64| self.grid[(a.rem_euclid(64) * 64 + b.rem_euclid(64)) as usize];
        let (a, b, c, d) = (g(u0, v0), g(u0 + 1, v0), g(u0, v0 + 1), g(u0 + 1, v0 + 1));
        (a * (1.0 - fu) + b * fu) * (1.0 - fv) + (c * (1.0 - fu) + d * fu) * fv
    }
}

impl Effect for Fire {
    fn info(&self) -> &'static EffectInfo {
        self.b.info
    }
    fn render(&mut self, t: f32, _dt: f32, _inp: &Inputs) -> Vec<Rgbf> {
        let v = &self.b.v;
        let sp = 0.4 + v.int("speed") / 100.0 * 3.0;
        let height = 0.25 + v.int("height") / 100.0 * 0.9;
        let pal = v.text("palette").to_string();
        self.b
            .pos
            .iter()
            .map(|[x, y]| {
                let n = 0.65 * self.noise(x * 9.0, y * 3.0 + t * sp)
                    + 0.35 * self.noise(x * 19.0 + 7.0, y * 6.0 + t * sp * 1.7);
                let heat = (n * 1.25 - (1.0 - y) / height + 0.45).clamp(0.0, 1.0);
                palette(&pal, heat, None)
            })
            .collect()
    }
}

impl Effect for Spectrum {
    fn info(&self) -> &'static EffectInfo {
        self.0.info
    }
    fn render(&mut self, _t: f32, _dt: f32, inp: &Inputs) -> Vec<Rgbf> {
        let v = &self.0.v;
        if inp.bands.is_empty() {
            return vec![[0.0; 3]; self.0.pos.len()];
        }
        let nb = inp.bands.len();
        let gain = 0.4 + v.int("sensitivity") / 100.0 * 1.6;
        let bars = v.text("style") != "glow";
        let pal = v.text("palette");
        self.0
            .pos
            .iter()
            .map(|[x, y]| {
                let band = ((x * nb as f32) as usize).min(nb - 1);
                let level = (inp.bands[band] * gain).clamp(0.0, 1.0);
                let value =
                    if bars { ((level - (1.0 - y)) * 6.0 + 1.0).clamp(0.0, 1.0) } else { level };
                if pal == "rainbow" {
                    hsv(x * 0.85, 1.0, value)
                } else {
                    palette(pal, value * (0.35 + 0.65 * if bars { 1.0 - y } else { level }), None)
                }
            })
            .collect()
    }
}

impl Effect for Pulse {
    fn info(&self) -> &'static EffectInfo {
        self.b.info
    }
    fn render(&mut self, _t: f32, dt: f32, inp: &Inputs) -> Vec<Rgbf> {
        let v = &self.b.v;
        let gain = 0.5 + v.int("sensitivity") / 100.0 * 2.0;
        let target = (inp.level * gain).min(1.0);
        let k = 1.0 - (-dt / if target > self.smooth { 0.04 } else { 0.25 }).exp();
        self.smooth += (target - self.smooth) * k;
        let lvl = self.smooth;
        let (a, b) = (v.rgb("a"), v.rgb("b"));
        let base = scale(a, 0.25 + 0.5 * lvl);
        let (spread, [cx, cy]) = (v.flag("from_centre"), v.centre());
        self.b
            .pos
            .iter()
            .map(|[x, y]| {
                let m = if spread {
                    let d = (x - cx).hypot((y - cy) * ASPECT) * 2.1;
                    ((lvl * 1.15 - d) * 3.0 + 1.0).clamp(0.0, 1.0)
                } else {
                    lvl
                };
                mix(base, b, m)
            })
            .collect()
    }
}

impl Effect for Monitor {
    fn info(&self) -> &'static EffectInfo {
        self.b.info
    }
    fn render(&mut self, _t: f32, dt: f32, inp: &Inputs) -> Vec<Rgbf> {
        let reading = match self.b.v.text("source") {
            "memory" => inp.system[1],
            "temperature" => inp.system[2],
            _ => inp.system[0],
        };
        // Glide towards each reading, so the bar moves smoothly between samples
        self.shown += (reading.clamp(0.0, 1.0) - self.shown) * (1.0 - (-dt / 0.35).exp());
        let (low, high, background) =
            (self.b.v.rgb("low"), self.b.v.rgb("high"), self.b.v.rgb("background"));
        let n = self.b.pos.len();
        let row = match self.b.v.text("row") {
            "all" => return vec![mix(low, high, self.shown); n],
            "function" => &self.rows[1],
            _ => &self.rows[0],
        };
        let mut out = vec![background; n];
        let m = row.len().max(1) as f32;
        // The whole bar takes the colour of the reading: green while idle, red under load. The rest of
        // the row glows faintly, so the bar is seen to be short rather than missing.
        let bar = mix(low, high, self.shown);
        let track = mix(background, bar, 0.12);
        for (j, &i) in row.iter().enumerate() {
            // The last lit key shows how far into it the reading goes; the first is always lit
            let fill = ((self.shown - j as f32 / m) * m).clamp(if j == 0 { 1.0 } else { 0.0 }, 1.0);
            out[i] = mix(track, bar, fill);
        }
        out
    }
}

impl Effect for Heatmap {
    fn info(&self) -> &'static EffectInfo {
        self.b.info
    }
    fn render(&mut self, _t: f32, dt: f32, inp: &Inputs) -> Vec<Rgbf> {
        let half_life = self.b.v.int("memory") * 60.0;
        let decay = 0.5f32.powf(dt / half_life.max(1.0));
        for h in &mut self.heat {
            *h *= decay;
        }
        for &i in &inp.presses {
            if let Some(h) = self.heat.get_mut(i) {
                *h += 1.0;
            }
        }
        // Relative to the most used key, and a few presses before anything glows at full
        let top = self.heat.iter().copied().fold(4.0f32, f32::max);
        let (name, background) = (self.b.v.text("palette"), self.b.v.rgb("background"));
        self.heat
            .iter()
            .map(|h| {
                let v = (h / top).sqrt();
                mix(background, palette(name, 0.25 + 0.75 * v, None), v)
            })
            .collect()
    }
}

/// The effect with `id` (the rainbow wave when unknown), set up with stored `values`.
pub fn create(id: &str, pos: &[[f32; 2]], values: &Map<String, Value>) -> Box<dyn Effect> {
    let info = info(id).unwrap_or(&EFFECTS[0]);
    let b = Base { info, pos: pos.to_vec(), v: Values::new(info, values) };
    let n = pos.len();
    let keys = crate::layout::keys(); // in the same order as the positions
    match info.id {
        "drift" => Box::new(Drift(b)),
        "breath" => Box::new(Breath(b)),
        "starlight" => {
            let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ 7);
            let hue = (0..n).map(|_| rng.next_f32()).collect();
            Box::new(Starlight { b, energy: vec![0.0; n], hue, rng })
        }
        "reactive" => Box::new(Reactive {
            b,
            energy: vec![0.0; n],
            color: vec![[0.0; 3]; n],
            ripples: Vec::new(),
            hue: 0.0,
        }),
        "fire" => {
            let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ 11);
            Box::new(Fire { b, grid: (0..64 * 64).map(|_| rng.next_f32()).collect() })
        }
        "spectrum" => Box::new(Spectrum(b)),
        "pulse" => Box::new(Pulse { b, smooth: 0.0 }),
        "monitor" => {
            let row = |codes: &[u8]| {
                let mut row: Vec<usize> = (0..n)
                    .filter(|&i| keys.get(i).is_some_and(|k| codes.contains(&k.code)))
                    .collect();
                row.sort_by(|a, b| pos[*a][0].total_cmp(&pos[*b][0]));
                row
            };
            let numbers: Vec<u8> = (0x1E..=0x27).chain([0x2D, 0x2E]).collect();
            let function: Vec<u8> = (0x3A..=0x45).collect();
            Box::new(Monitor { b, rows: [row(&numbers), row(&function)], shown: 0.0 })
        }
        "heatmap" => Box::new(Heatmap { b, heat: vec![0.0; n] }),
        _ => Box::new(Wave(b)),
    }
}

#[cfg(test)]
mod tests {
    use crate::layout::positions;

    use super::super::Inputs;
    use super::*;

    #[test]
    fn system_monitor_fills_its_row() {
        let (_, pos) = positions();
        let mut fx = create("monitor", pos, &Map::new());
        let half = Inputs { system: [0.5, 0.0, 0.0], ..Inputs::default() };
        let mut colors = vec![];
        for _ in 0..200 {
            colors = fx.render(0.0, 0.05, &half); // long enough to settle on the reading
        }
        let row: Vec<usize> = (0..pos.len())
            .filter(|&i| (0x1E..=0x27).contains(&crate::layout::keys()[i].code))
            .collect();
        assert_eq!(row.len(), 10, "1 to 0");
        let glow = |i: usize| colors[i].iter().sum::<f32>();
        let key =
            |code: u8| (0..pos.len()).find(|&i| crate::layout::keys()[i].code == code).unwrap();
        assert!(glow(key(0x1E)) > 0.6 && glow(key(0x22)) > 0.6, "1 and 5 are lit at 50 %");
        let track = glow(key(0x25));
        assert!(track < 0.6 && glow(key(0x2E)) < 0.6, "8 and = only glow faintly");
        assert!(glow(key(0x29)) < track, "Esc keeps the background, darker than the track");
    }

    #[test]
    fn heat_map_glows_where_keys_are_pressed() {
        let (_, pos) = positions();
        let mut fx = create("heatmap", pos, &Map::new());
        let mut colors = vec![];
        for _ in 0..8 {
            colors = fx.render(0.0, 0.1, &Inputs { presses: vec![5], ..Inputs::default() });
        }
        let glow = |i: usize| colors[i].iter().sum::<f32>();
        assert!(glow(5) > 1.0 && glow(6) < 0.2, "{} {}", glow(5), glow(6));
    }
}
