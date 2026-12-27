//! Everything that moves: flakes, drifts, rain, droplets, leaves, fireflies.
//! Units are screen pixels at 100% scaling; `scale` converts at the end.
use crate::gpu::Quad;
use crate::sky::{Kind, Season};

/// A top edge that snow can lie on. `open` marks the 6 px cells not covered by another window.
#[derive(Clone, Debug, PartialEq)]
pub struct Ledge { pub id: isize, pub x: f32, pub y: f32, pub w: f32, pub open: Vec<bool>, /** The taskbar, where snowballs can be rolled. */ pub bar: bool }
pub const CELL: f32 = 6.0;

/// What the simulation is told each frame.
#[derive(Clone, Copy)]
pub struct World {
    pub kind: Kind,
    pub power: f32,
    pub wind: f32,
    pub cold: bool,
    pub season: Season,
    pub sun: f32,
    /// Seconds since the last key press or mouse move.
    pub idle: f32,
    /// The user's intensity setting; 1 is normal.
    pub level: f32,
    pub warm_night: bool,
    pub cursor: (f32, f32),
    /// The left mouse button is down.
    pub held: bool,
    pub snowballs: bool,
}

struct Drift { ledge: Ledge, h: Vec<f32> }

#[derive(Clone, Copy, PartialEq)]
enum What { Flake, Clump, Rain, Splash, Leaf, Petal, Firefly }

struct Bit { what: What, x: f32, y: f32, vx: f32, vy: f32, /** Nearness, 0..1. */ z: f32, rot: f32, seed: f32, age: f32, life: f32 }
/// A snowball. `snow` is its area in square pixels, which sets its radius.
struct Ball { x: f32, y: f32, vx: f32, vy: f32, snow: f32, roll: f32, seed: f32, flying: bool, idle: f32, /** Held by the cursor. */ grip: bool, /** Lifted off the taskbar. */ up: bool,
    /// Balls stacked on this one, lowest first. Two of them make a snowman.
    on: Vec<Part>,
    /// A finished snowman's bottom radius, and how dressed it is, 0..1.
    size: f32, dress: f32 }
struct Part { x: f32, y: f32, snow: f32, seed: f32, roll: f32 }
fn radius(snow: f32) -> f32 { (snow / 3.1416).sqrt() }
/// Middle and head, next to the bottom ball.
const BODY: [f32; 2] = [0.68, 0.45];
impl Ball {
    fn r(&self) -> f32 { radius(self.snow) }
    /// Top of the stack: height and radius of the highest ball.
    fn top(&self) -> (f32, f32) { self.on.last().map_or((self.y - self.r(), self.r()), |p| (p.y - radius(p.snow), radius(p.snow))) }

    /// Eases stacked balls into place and grows them into a well-shaped snowman.
    fn build(&mut self, dt: f32, melt: f32) {
        let k = (dt * 7.0).min(1.0);
        if self.on.len() == 2 {
            if self.size == 0.0 {
                let all = self.snow + self.on.iter().map(|p| p.snow).sum::<f32>();
                self.size = radius(all / (1.0 + BODY[0] * BODY[0] + BODY[1] * BODY[1])).clamp(20.0, 27.0);
            }
            self.size -= melt * dt;
            let area = |r: f32| 3.1416 * r * r;
            self.snow += (area(self.size) - self.snow) * k;
            for (p, b) in self.on.iter_mut().zip(BODY) { p.snow += (area(self.size * b) - p.snow) * k }
            self.dress = (self.dress + dt * if self.dress > 0.0 || (self.r() - self.size).abs() < 0.6 { 1.6 } else { 0.0 }).min(1.0);
        } else if let Some(p) = self.on.first_mut() {
            // The bigger of two always ends up below.
            if p.snow > self.snow { let d = (p.snow - self.snow) * k * 0.6; p.snow -= d; self.snow += d }
        }
        let (mut y, mut r) = (self.y, self.r());
        for (p, sink) in self.on.iter_mut().zip([0.84, 0.75]) {
            let own = radius(p.snow);
            y -= (r + own) * sink;
            r = own;
            p.x += (self.x - p.x) * k;
            p.y += (y - p.y) * k;
            p.roll *= 1.0 - k * 0.5;
        }
    }
}
/// Snow is packed looser in a ball than on the ground, so a light dusting is enough to play with.
const FLUFF: f32 = 2.6;
const BIGGEST: f32 = 2100.0;

struct Bead { x: f32, y: f32, r: f32, slide: f32, age: f32 }

pub struct Sim {
    size: (f32, f32),
    bits: Vec<Bit>,
    beads: Vec<Bead>,
    drifts: Vec<Drift>,
    balls: Vec<Ball>,
    was_held: bool,
    /// A press that began on the taskbar is still going on.
    rolling: bool,
    /// The cursor's recent top speed, so slowing down just before letting go still throws.
    flick: (f32, f32),
    t: f32,
    rng: u32,
    /// How present the weather is: low while working, 1 when idle.
    pub mood: f32,
    frost: f32,
    fog: f32,
    flash: f32,
    next_flash: f32,
    star: Option<(f32, f32, f32)>,
    next_star: f32,
    gust: f32,
    mouse: (f32, f32),
    push: (f32, f32),
}

fn smooth(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

impl Sim {
    pub fn new(w: f32, h: f32) -> Self {
        Sim { size: (w, h), bits: vec![], beads: vec![], drifts: vec![], balls: vec![], was_held: false, rolling: false, flick: (0.0, 0.0), t: 0.0, rng: 0x9E3779B9, mood: 0.3, frost: 0.0, fog: 0.0, flash: 0.0, next_flash: 12.0,
            star: None, next_star: 20.0, gust: 0.0, mouse: (-1e4, -1e4), push: (0.0, 0.0) }
    }
    fn r(&mut self) -> f32 {
        self.rng ^= self.rng << 13; self.rng ^= self.rng >> 17; self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 { a + (b - a) * self.r() }

    /// True when there is nothing to draw, so the app can sleep.
    pub fn quiet(&self, w: &World) -> bool {
        self.bits.is_empty() && self.balls.is_empty() && self.beads.is_empty() && self.frost < 0.01 && self.fog < 0.01 && self.flash < 0.01 && self.star.is_none()
            && self.drifts.iter().all(|d| d.h.iter().all(|h| *h < 0.3)) && self.wanted(w).1 == 0
            && !(w.kind == Kind::Clear && w.sun < -8.0 && w.idle > 40.0)
    }

    /// What should be falling now, and how many of it.
    fn wanted(&self, w: &World) -> (What, usize) {
        let area = self.size.0 * self.size.1 / (1920.0 * 1080.0);
        let (what, n) = match w.kind {
            Kind::Snow => (What::Flake, 120.0 + 330.0 * w.power),
            Kind::Rain | Kind::Storm => (What::Rain, 90.0 + 200.0 * w.power),
            _ => match w.season {
                Season::Autumn => (What::Leaf, 20.0),
                Season::Spring => (What::Petal, 26.0),
                Season::Summer if w.sun < -4.0 => (What::Firefly, 24.0),
                _ => (What::Flake, 0.0),
            },
        };
        (what, (n * self.mood * w.level * area) as usize)
    }

    /// Follows windows as they move, open and close. Snow rides along on a slow
    /// drag, is shaken off by a fast one, and falls when a window goes away.
    pub fn set_ledges(&mut self, now: Vec<Ledge>) {
        let mut old = std::mem::take(&mut self.drifts);
        for l in now {
            let n = l.open.len();
            let mut h = vec![0.0; n];
            if let Some(i) = old.iter().position(|d| d.ledge.id == l.id) {
                let d = old.swap_remove(i);
                let moved = (l.x - d.ledge.x).hypot(l.y - d.ledge.y);
                let shake = if moved > 1.0 { (moved / 90.0).clamp(0.03, 1.0) } else { 0.0 };
                for (k, v) in d.h.iter().enumerate() {
                    let lost = if k >= n || !l.open[k] { *v } else { v * shake };
                    if k < n { h[k] = v - lost }
                    if d.ledge.open[k] { self.shed(d.ledge.x + k as f32 * CELL, d.ledge.y, lost) }
                }
            }
            self.drifts.push(Drift { ledge: l, h });
        }
        for d in old {
            for (k, v) in d.h.iter().enumerate() { if d.ledge.open[k] { self.shed(d.ledge.x + k as f32 * CELL, d.ledge.y, *v) } }
        }
    }
    fn shed(&mut self, x: f32, y: f32, amount: f32) {
        // One clump for about every 3 px of height, so light dustings fall as a few flakes.
        if self.bits.len() < 1800 && self.r() < amount / 3.0 {
            let (vx, vy, z, seed, up) = (self.range(-26.0, 26.0), self.range(-10.0, 60.0), self.range(0.45, 1.0), self.r(), self.range(0.0, amount));
            self.bits.push(Bit { what: What::Clump, x, y: y - up, vx, vy, z, rot: 0.0, seed, age: 0.0, life: 1e9 });
        }
    }

    fn spawn(&mut self, what: What, anywhere: bool) {
        let (w, h) = self.size;
        // Squaring keeps most of them far away and small, with a few close.
        let z = 0.15 + 0.85 * self.r().powi(2);
        let (x, seed, rot) = (self.range(-0.1, 1.1) * w, self.r(), self.range(0.0, 6.28));
        let y = if anywhere || what == What::Firefly { self.range(0.0, h) } else { self.range(-90.0, -10.0) };
        let life = if what == What::Firefly { self.range(7.0, 16.0) } else { 1e9 };
        self.bits.push(Bit { what, x, y, vx: 0.0, vy: 0.0, z, rot, seed, age: 0.0, life });
    }
    #[cfg(feature = "snapshot")]
    pub fn fill(&mut self, w: &World) {
        self.mood = self.aim(w);
        let (what, n) = self.wanted(w);
        for _ in 0..n { self.spawn(what, true) }
    }

    #[cfg(feature = "snapshot")]
    pub fn put_snowman(&mut self, x: f32, y: f32) {
        let part = |snow, seed| Part { x, y: y - 60.0, snow, seed, roll: 0.0 };
        self.balls.push(Ball { x, y, vx: 0.0, vy: 0.0, snow: 1500.0, roll: 0.0, seed: 0.3, flying: false, idle: 0.0, grip: false, up: false, on: vec![part(900.0, 0.6), part(500.0, 0.8)], size: 0.0, dress: 0.0 });
    }

    fn aim(&self, w: &World) -> f32 { 0.20 + 0.22 * smooth(5.0, 30.0, w.idle) + 0.33 * smooth(30.0, 110.0, w.idle) }

    /// Adds snow at x, spread over a few cells.
    fn settle(h: &mut [f32], open: &[bool], x: f32, amount: f32, cap: f32) {
        let k = (x / CELL) as i32;
        for (o, share) in [(-2, 0.1), (-1, 0.22), (0, 0.36), (1, 0.22), (2, 0.1)] {
            let i = k + o;
            if i >= 0 && (i as usize) < h.len() && open[i as usize] { let v = &mut h[i as usize]; *v += amount * share * (1.0 - *v / cap).max(0.0) }
        }
    }

    pub fn step(&mut self, dt: f32, w: &World) {
        let dt = dt.min(0.05);
        self.t += dt;
        let t = self.t;
        // Fade back quickly when work resumes, build up slowly when it stops.
        let aim = self.aim(w);
        self.mood += (aim - self.mood) * (dt / if aim < self.mood { 1.6 } else { 9.0 }).min(1.0);
        let icy = w.kind == Kind::Snow || w.cold;
        let f = if icy { smooth(90.0, 240.0, w.idle) } else { 0.0 };
        self.frost += (f - self.frost) * (dt / if f < self.frost { 0.9 } else { 14.0 }).min(1.0);
        let f = if w.kind == Kind::Fog { w.power } else { 0.0 };
        self.fog += (f - self.fog) * (dt / 5.0).min(1.0);

        // Wind: the real one outside, plus slow gusts.
        self.gust = (t * 0.13).sin() * 0.6 + (t * 0.37 + 1.0).sin() * 0.3 + (t * 0.71 + 2.0).sin() * 0.15;
        let wind = (w.wind * 7.0).clamp(-90.0, 90.0) + self.gust * (14.0 + 26.0 * self.mood);

        // The cursor stirs the air.
        let v = ((w.cursor.0 - self.mouse.0) / dt.max(0.001), (w.cursor.1 - self.mouse.1) / dt.max(0.001));
        let v = if self.mouse.0 < -9e3 { (0.0, 0.0) } else { (v.0.clamp(-1600.0, 1600.0), v.1.clamp(-1600.0, 1600.0)) };
        self.mouse = w.cursor;
        if v.0.hypot(v.1) >= self.flick.0.hypot(self.flick.1) { self.flick = v } else {
            let k = (dt * 9.0).min(1.0);
            self.flick = (self.flick.0 + (v.0 - self.flick.0) * k, self.flick.1 + (v.1 - self.flick.1) * k);
        }
        let ease = (dt * 10.0).min(1.0);
        self.push = (self.push.0 + (v.0 - self.push.0) * ease, self.push.1 + (v.1 - self.push.1) * ease);

        let (what, n) = self.wanted(w);
        let have = self.bits.iter().filter(|b| b.what == what).count();
        if have < n {
            // Arrive gradually, never as a sheet.
            let rate = (n as f32 / if what == What::Rain { 0.8 } else { 9.0 }).max(1.0) * dt;
            let k = rate as usize + (self.r() < rate.fract()) as usize;
            for _ in 0..k.min(n - have) { self.spawn(what, false) }
        }

        let (sw, sh) = self.size;
        let mut splashes = vec![];
        let mut bits = std::mem::take(&mut self.bits);
        let extra = have.saturating_sub(n);
        let mut dropped = 0;
        bits.retain_mut(|b| {
            b.age += dt;
            let (tvx, tvy) = match b.what {
                What::Flake => (wind * (0.4 + 0.8 * b.z) + (t * (0.5 + b.seed) + b.seed * 40.0).sin() * (10.0 + 16.0 * b.z), 20.0 + 58.0 * b.z + 10.0 * b.seed),
                What::Clump => (wind * 0.3, 210.0 + 160.0 * b.seed),
                What::Rain => (wind * 2.6, 820.0 + 900.0 * b.z),
                What::Splash => (b.vx, b.vy + 900.0 * dt),
                What::Leaf | What::Petal => (wind * 1.3 + (t * 1.1 + b.seed * 30.0).sin() * 60.0, 34.0 + 34.0 * b.z + (t * 2.2 + b.seed * 30.0).cos() * 22.0),
                What::Firefly => ((t * 0.45 + b.seed * 50.0).sin() * 26.0, (t * 0.6 + b.seed * 90.0).cos() * 18.0),
            };
            if b.what == What::Splash { (b.vx, b.vy) = (tvx, tvy) } else {
                let k = (dt * match b.what { What::Clump => 1.6, What::Rain => 9.0, _ => 2.4 }).min(1.0);
                b.vx += (tvx - b.vx) * k;
                b.vy += (tvy - b.vy) * k;
            }
            if matches!(b.what, What::Flake | What::Leaf | What::Petal | What::Firefly | What::Clump) {
                let (dx, dy) = (b.x - w.cursor.0, b.y - w.cursor.1);
                let d2 = dx * dx + dy * dy;
                if d2 < 130.0 * 130.0 {
                    let d = d2.sqrt().max(1.0);
                    let k = (1.0 - d / 130.0).powi(2) * (0.4 + 0.6 * b.z);
                    b.vx += (self.push.0 * 1.3 + dx / d * 130.0) * k * dt * 5.0;
                    b.vy += (self.push.1 * 1.3 + dy / d * 130.0) * k * dt * 5.0;
                }
            }
            let y0 = b.y;
            b.x += b.vx * dt;
            b.y += b.vy * dt;
            b.rot += dt * (b.seed - 0.5) * 1.6;
            // Wrap sideways so wind does not empty one side.
            if b.what != What::Splash { if b.x < -0.12 * sw { b.x += 1.22 * sw } else if b.x > 1.12 * sw { b.x -= 1.22 * sw } }
            // Land on windows and the taskbar. Far-away flakes pass behind.
            if b.vy > 0.0 && b.z > 0.38 && matches!(b.what, What::Flake | What::Clump | What::Rain) {
                for d in &mut self.drifts {
                    let (lx, k) = (b.x - d.ledge.x, ((b.x - d.ledge.x) / CELL) as usize);
                    if lx < 0.0 || k >= d.h.len() || !d.ledge.open[k] { continue }
                    let top = d.ledge.y - d.h[k] * 0.7;
                    if y0 <= top && b.y > top {
                        let luck = (b.seed * 977.0 + d.ledge.y * 0.37).fract();
                        if b.what == What::Rain {
                            if luck < 0.5 { splashes.push((b.x, d.ledge.y, b.z)) }
                            return luck >= 0.5;
                        }
                        if luck < 0.75 {
                            Self::settle(&mut d.h, &d.ledge.open, lx, (2.0 + 5.0 * b.z * b.z) * if d.ledge.bar { 1.8 } else { 1.0 }, 15.0);
                            return false;
                        }
                    }
                }
            }
            if b.age > b.life || b.y > sh + 20.0 || b.y < -400.0 { return false }
            // A change of weather lets the old kind finish falling; a surplus thins out off-screen only.
            if b.what == what && b.y < 0.0 && dropped < extra { dropped += 1; return false }
            true
        });
        self.bits = bits;
        for (x, y, z) in splashes {
            for _ in 0..3 {
                let (vx, vy, life, seed) = (self.range(-55.0, 55.0), self.range(-120.0, -50.0), self.range(0.12, 0.28), self.r());
                if self.bits.len() < 1800 { self.bits.push(Bit { what: What::Splash, x, y: y - 1.0, vx, vy, z, rot: 0.0, seed, age: 0.0, life }) }
            }
        }

        // Drifts slump smooth, melt slowly, faster in rain or when it is not snowing.
        let melt = dt * match w.kind { Kind::Snow => 0.012, Kind::Rain | Kind::Storm => 1.2, _ => 0.10 };
        for d in &mut self.drifts {
            for k in 0..d.h.len() {
                d.h[k] = (d.h[k] - melt).max(0.0);
                // The cursor brushes snow away.
                let (dx, dy) = (d.ledge.x + k as f32 * CELL - w.cursor.0, d.ledge.y - w.cursor.1);
                if !d.ledge.bar && dx.abs() < 26.0 && dy.abs() < 22.0 && self.push.0.hypot(self.push.1) > 60.0 { d.h[k] *= 1.0 - (dt * 7.0).min(1.0) }
            }
            for k in 1..d.h.len() {
                let g = d.h[k] - d.h[k - 1];
                if g.abs() > 1.1 && d.ledge.open[k] && d.ledge.open[k - 1] { let m = (g.abs() - 1.1) * g.signum() * (dt * 3.0).min(0.4); d.h[k] -= m; d.h[k - 1] += m }
            }
        }

        self.roll_balls(dt, w);

        // Droplets gather on the glass in rain, mostly when nobody is working.
        let wet = matches!(w.kind, Kind::Rain | Kind::Storm);
        let most = if wet { (70.0 * smooth(0.28, 0.75, self.mood) * w.level.min(1.5)) as usize } else { 0 };
        if self.beads.len() < most && self.r() < dt * 7.0 {
            let (x, y, r) = (self.r() * sw, self.r() * sh * 0.9, self.range(2.0, 6.5));
            self.beads.push(Bead { x, y, r, slide: 0.0, age: 0.0 });
        }
        let over = self.beads.len() > most;
        let (a, b) = (self.r(), self.r());
        let n = self.beads.len().max(1);
        if let Some(d) = self.beads.get_mut((a * n as f32) as usize) { if d.r > 4.0 && b < dt * 1.6 { d.slide = 30.0 + 90.0 * b / dt.max(0.001) } }
        self.beads.retain_mut(|d| {
            d.age += dt;
            d.r += dt * if over { -2.5 } else { 0.05 };
            if d.slide > 0.0 {
                d.y += d.slide * dt * (0.55 + 0.45 * (t * 3.0 + d.x).sin());
                d.x += (t * 2.0 + d.y * 0.05).sin() * dt * 6.0;
                d.r -= dt * 0.35;
            }
            d.r > 1.0 && d.y < sh + 10.0
        });

        // Lightning is one soft swell of light, never a strobe.
        self.flash = (self.flash - dt * 1.5).max(0.0);
        self.next_flash -= dt;
        if self.next_flash < 0.0 {
            self.next_flash = self.range(22.0, 60.0);
            if w.kind == Kind::Storm { self.flash = 1.0 }
        }
        self.next_star -= dt;
        if self.next_star < 0.0 {
            self.next_star = self.range(18.0, 50.0);
            if w.kind == Kind::Clear && w.sun < -8.0 && w.idle > 40.0 { self.star = Some((self.range(0.25, 0.95) * sw, self.range(0.03, 0.35) * sh, 0.0)) }
        }
        if let Some(s) = &mut self.star { s.2 += dt; if s.2 > 1.1 { self.star = None } }
    }

    /// Holding the left button and sweeping along the taskbar packs its snow into a ball, which
    /// rolls and grows. Moving up lifts the ball; letting go throws or drops it.
    fn roll_balls(&mut self, dt: f32, w: &World) {
        let before = std::mem::replace(&mut self.was_held, w.held);
        let pressed = w.held && !before;
        self.rolling &= w.held;
        if !w.snowballs { self.balls.clear(); self.rolling = false; return }
        let Some(bar) = self.drifts.iter().position(|d| d.ledge.bar) else {
            for b in std::mem::take(&mut self.balls) { self.burst(&b) }
            return;
        };
        let (x0, y0, x1) = (self.drifts[bar].ledge.x, self.drifts[bar].ledge.y, self.drifts[bar].ledge.x + self.drifts[bar].ledge.w);
        let (cx, cy) = w.cursor;
        let px = self.push.0;
        let low = cy > y0 - 26.0 && cx > x0 && cx < x1;
        // Dragging something else down onto the taskbar does not count.
        self.rolling |= pressed && low;
        let low = low && self.rolling;
        if before && !w.held {
            let (fx, fy) = self.flick;
            for b in self.balls.iter_mut().filter(|b| b.grip) {
                b.grip = false;
                if b.up || fy < -220.0 {
                    (b.up, b.flying) = (false, true);
                    (b.vx, b.vy) = ((fx * 1.1).clamp(-1500.0, 1500.0), (fy * 1.25).clamp(-1500.0, 900.0));
                }
            }
        }
        // Until the button is released, the ball in hand stays with the cursor.
        let near = self.balls.iter().position(|b| b.grip).or_else(|| (0..self.balls.len())
            .filter(|&i| low && self.rolling && self.balls[i].on.is_empty() && !self.balls[i].flying && (self.balls[i].x - cx).abs() < self.balls[i].r() + 60.0)
            .min_by(|&i, &j| (self.balls[i].x - cx).abs().total_cmp(&(self.balls[j].x - cx).abs())));
        if low && px.abs() > 50.0 {
            let d = &mut self.drifts[bar];
            let mut got = 0.0;
            for k in 0..d.h.len() {
                let dx = d.ledge.x + (k as f32 + 0.5) * CELL - cx;
                if dx.abs() < 20.0 { let v = d.h[k] * (dt * 16.0).min(1.0); d.h[k] -= v; got += v * CELL }
            }
            if got > 0.0 {
                match near {
                    // Growth slows as it gets big.
                    Some(i) => { let b = &mut self.balls[i]; b.snow += got * FLUFF * (1.0 - b.snow / BIGGEST).max(0.0) }
                    None if self.balls.iter().filter(|b| b.on.is_empty()).count() < 3 && self.balls.len() < 7 => { let seed = self.r(); self.balls.push(Ball { x: cx, y: y0, vx: px, vy: 0.0, snow: got * FLUFF, roll: 0.0, seed, flying: false, idle: 0.0, grip: true, up: false, on: vec![], size: 0.0, dress: 0.0 }) }
                    None => {}
                }
            }
        }
        if let Some(b) = near.and_then(|i| self.balls.get_mut(i)) {
            b.grip = true;
            b.idle = 0.0;
            b.up = !low;
            if low {
                // Keep it just ahead of the cursor, on the side it is being pushed towards.
                let side = if px.abs() > 30.0 { px.signum() } else { (b.x - cx).signum() };
                let to = cx + side * (b.r() * 0.7 + 6.0);
                b.vx += ((to - b.x) * 20.0 - b.vx) * (dt * 30.0).min(1.0);
            } else {
                // In the hand: follow closely, with a little weight.
                let k = (dt * 24.0).min(1.0) / dt.max(0.001);
                (b.vx, b.vy) = ((cx - b.x) * k, (cy - b.y) * k);
            }
        }
        let mut broken = vec![];
        // A ball let go over another settles on top of it.
        let mut i = 0;
        while i < self.balls.len() {
            let (x, y, r, falling) = { let b = &self.balls[i]; (b.x, b.y, b.r(), b.flying && b.vy >= 0.0) };
            let under = (0..self.balls.len()).filter(|_| falling).find(|&j| {
                let o = &self.balls[j];
                let (top, or) = o.top();
                j != i && !o.flying && !o.grip && (o.x - x).abs() < (r + or) * 0.8 + 3.0 && y + r * 0.6 > top
            });
            if let Some(j) = under {
                let b = self.balls.remove(i);
                let j = if j > i { j - 1 } else { j };
                if self.balls[j].on.len() < 2 {
                    let o = &mut self.balls[j];
                    (o.vx, o.idle) = (0.0, 0.0);
                    o.on.push(Part { x: b.x, y: b.y, snow: b.snow, seed: b.seed, roll: b.roll });
                } else { broken.push(b) } // a snowman has all the balls it needs
            } else { i += 1 }
        }
        let mut balls = std::mem::take(&mut self.balls);
        balls.retain_mut(|b| {
            let r = b.r();
            b.x += b.vx * dt;
            b.roll += b.vx * dt / r.max(3.0);
            if b.x < x0 + r { b.x = x0 + r; b.vx = b.vx.abs() * 0.4 }
            if b.x > x1 - r { b.x = x1 - r; b.vx = -b.vx.abs() * 0.4 }
            if b.up {
                b.y += b.vy * dt;
            } else if b.flying {
                let was = b.y;
                b.idle += dt;
                b.vy += 1500.0 * dt;
                b.y += b.vy * dt;
                // It bursts on the first window or taskbar edge it comes down on,
                // unless it is set down gently on the taskbar.
                let hit = self.drifts.iter().find(|d| {
                    let k = (b.x - d.ledge.x) / CELL;
                    b.vy > 0.0 && k >= 0.0 && d.ledge.open.get(k as usize) == Some(&true) && was + r <= d.ledge.y + 1.0 && b.y + r > d.ledge.y
                });
                if hit.map_or(b.y + r > y0, |d| d.ledge.bar) && b.vy < 560.0 { b.flying = false; b.idle = 0.0 }
                else if hit.is_some() || b.y > y0 { broken.push(Ball { on: vec![], ..*b }); return false }
            } else {
                b.y = y0 - r + 1.0;
                b.vx *= 1.0 - (dt * 1.8).min(1.0);
                b.idle += dt;
                let rain = matches!(w.kind, Kind::Rain | Kind::Storm);
                if b.on.len() == 2 {
                    // A snowman lasts while it snows, and shrinks slowly once it does not.
                    b.build(dt, if rain { 0.25 } else if w.kind != Kind::Snow { 0.04 } else if b.idle > 2400.0 { 0.02 } else { 0.0 });
                    if b.size < 8.0 { broken.push(Ball { on: vec![], ..*b }); return false }
                } else {
                    // Left alone, a ball slowly melts away.
                    b.snow -= dt * (0.15 + b.snow * if b.idle > 180.0 { 0.03 } else { 0.0 } + if rain { 12.0 } else { 0.0 });
                    b.build(dt, 0.0);
                }
            }
            b.snow > 8.0
        });
        self.balls = balls;
        for b in &broken { self.burst(b) }
    }
    fn burst(&mut self, b: &Ball) {
        let r = b.r();
        for d in &mut self.drifts {
            // Leave some of it lying where it landed.
            if (d.ledge.y - b.y).abs() < r + 24.0 { for k in -2..3 { Self::settle(&mut d.h, &d.ledge.open, b.x - d.ledge.x + k as f32 * r * 0.5, r * 0.9, 15.0) } }
        }
        for _ in 0..(6.0 + r * 1.3) as usize {
            let (vx, vy, seed, z) = (self.range(-150.0, 150.0) + b.vx * 0.25, self.range(-260.0, -40.0), self.r(), self.range(0.2, 0.9));
            let (dx, dy) = (self.range(-r, r) * 0.7, self.range(-r, r) * 0.7);
            // Short-lived, so a burst does not land and pile up twice.
            self.bits.push(Bit { what: What::Splash, x: b.x + dx, y: b.y + dy, vx, vy, z, rot: 1.0, seed, age: 0.0, life: 0.35 + 0.35 * seed });
        }
    }

    /// Everything to draw, back to front. `s` is the display scale.
    pub fn quads(&self, w: &World, s: f32, out: &mut Vec<Quad>) {
        out.clear();
        let (sw, sh) = self.size;
        let mut put = |kind: i32, x: f32, y: f32, hw: f32, hh: f32, rot: f32, seed: f32, extra: f32, c: [f32; 4]| {
            out.push(Quad { p: [x * s, y * s], s: [hw * s, hh * s], rot, kind: kind as f32, seed, extra, c });
        };
        let full = |put: &mut dyn FnMut(i32, f32, f32, f32, f32, f32, f32, f32, [f32; 4]), kind, extra, c: [f32; 4]| if c[3] > 0.003 { put(kind, sw / 2.0, sh / 2.0, sw / 2.0, sh / 2.0, 0.0, 0.0, extra, c) };
        if w.warm_night {
            full(&mut put, 3, 0.0, [0.16, 0.05, 0.0, 0.15 * (1.0 - smooth(-9.0, 0.0, w.sun))]);
            let gold = smooth(-5.0, 0.5, w.sun) * (1.0 - smooth(2.0, 8.0, w.sun));
            if matches!(w.kind, Kind::Clear | Kind::Cloudy) { full(&mut put, 3, 0.0, [1.0, 0.55, 0.25, 0.045 * gold]) }
        }
        if self.fog > 0.01 {
            for i in 0..7 {
                let f = i as f32;
                let x = ((f * 0.171 + self.t * (0.004 + 0.0016 * f)).fract() * 1.8 - 0.4) * sw;
                let lum = 0.55 + 0.35 * smooth(-8.0, 6.0, w.sun);
                put(4, x, sh * (0.55 + 0.42 * (f * 0.37).fract()), sw * 0.42, sh * 0.34, 0.0, f * 0.13, 0.0, [lum, lum * 1.02, lum * 1.05, self.fog * (0.10 + 0.24 * self.mood)]);
            }
        }
        // Fainter while working, clearer when idle.
        let show = 0.46 + 0.36 * smooth(0.2, 0.75, self.mood);
        let bit = |b: &Bit, put: &mut dyn FnMut(i32, f32, f32, f32, f32, f32, f32, f32, [f32; 4])| {
            let z = b.z;
            match b.what {
                What::Flake => {
                    let r = 1.8 + 2.7 * z;
                    put(0, b.x, b.y, r, r, 0.0, b.seed, 0.0, [1.0, 1.0, 1.0, show * (0.55 + 0.45 * z)]);
                }
                What::Clump => { let r = 2.0 + 3.6 * z; put(0, b.x, b.y, r, r, 0.0, b.seed, 0.0, [1.0, 1.0, 1.0, 0.9]) }
                What::Rain => {
                    let len = 7.0 + 17.0 * z;
                    put(2, b.x, b.y, 0.55 + 0.5 * z, len, -(b.vx.atan2(b.vy)), 0.0, 0.0, [0.58, 0.68, 0.82, show * (0.24 + 0.36 * z)]);
                }
                What::Splash if b.rot > 0.0 => { let (k, r) = (1.0 - b.age / b.life, 2.0 + 2.6 * z); put(0, b.x, b.y, r, r, 0.0, 0.0, 0.0, [1.0, 1.0, 1.0, 0.9 * k]) }
                What::Splash => { let k = 1.0 - b.age / b.life; put(0, b.x, b.y, 1.5, 1.5, 0.0, 0.0, 0.0, [0.72, 0.82, 0.95, 0.8 * k * show]) }
                What::Leaf => {
                    let c = [[0.80, 0.36, 0.12], [0.86, 0.56, 0.16], [0.62, 0.22, 0.12]][(b.seed * 2.99) as usize];
                    put(7, b.x, b.y, 5.0 + 5.0 * z, 7.0 + 7.0 * z, b.rot * 2.0, b.seed, 1.0, [c[0], c[1], c[2], show * 0.95]);
                }
                What::Petal => put(7, b.x, b.y, 3.5 + 3.5 * z, 4.5 + 4.5 * z, b.rot * 2.0, b.seed, 0.0, [1.0, 0.74, 0.82, show * 0.95]),
                What::Firefly => {
                    let k = smooth(0.0, 1.5, b.age) * smooth(0.0, 1.5, b.life - b.age) * (0.55 + 0.45 * (self.t * 1.8 + b.seed * 60.0).sin());
                    put(9, b.x, b.y, 11.0 + 8.0 * z, 11.0 + 8.0 * z, 0.0, 0.0, 0.0, [0.86, 1.0, 0.42, k * show]);
                }
            }
        };
        for b in self.bits.iter().filter(|b| b.z <= 0.6) { bit(b, &mut put) }
        for d in &self.drifts {
            for k in 0..d.h.len() {
                if !d.ledge.open[k] || d.h[k] < 0.15 { continue }
                let next = |i: usize| d.h.get(i).copied().filter(|_| d.ledge.open.get(i) == Some(&true)).unwrap_or(0.0);
                let left = if k > 0 { next(k - 1) } else { 0.0 };
                // Edge heights are shared with the neighbours, so the outline is unbroken.
                let (a, b) = ((left + d.h[k]) / 2.0, (d.h[k] + next(k + 1)) / 2.0);
                put(5, d.ledge.x + (k as f32 + 0.5) * CELL, d.ledge.y - 9.0, CELL / 2.0, 10.0, 0.0, a * s, b * s, [1.0, 1.0, 1.0, 0.96]);
            }
        }
        for b in &self.balls {
            let r = b.r();
            put(1, b.x, b.y, r, r, 0.0, b.seed, b.roll, [1.0; 4]);
            for p in &b.on { let r = radius(p.snow); put(1, p.x, p.y, r, r, 0.0, p.seed, p.roll, [1.0; 4]) }
            if b.dress > 0.0 { let k = r * 1.15; put(10, b.x, b.y + r - 2.8 * r, k, k, 0.0, b.seed, smooth(0.0, 1.0, b.dress), [1.0; 4]) }
        }
        for b in self.bits.iter().filter(|b| b.z > 0.6) { bit(b, &mut put) }
        for d in &self.beads {
            let k = smooth(0.0, 0.8, d.age) * smooth(1.0, 2.0, d.r);
            put(8, d.x, d.y, d.r, d.r * if d.slide > 0.0 { 1.35 } else { 1.08 }, 0.0, 0.0, 0.0, [1.0, 1.0, 1.0, 0.85 * k]);
        }
        if let Some((x, y, age)) = self.star {
            let (dx, dy) = (-0.82, 0.57);
            put(2, x + dx * age * 620.0, y + dy * age * 620.0, 1.3, 95.0, dx.atan2(-dy) + std::f32::consts::PI, 0.0, 0.0, [1.0, 0.97, 0.88, 0.85 * smooth(0.0, 0.2, age) * smooth(1.1, 0.5, age)]);
        }
        full(&mut put, 6, self.frost, [0.90, 0.95, 1.0, 0.44 * self.frost]);
        full(&mut put, 3, 0.0, [0.80, 0.86, 1.0, 0.13 * self.flash * self.flash]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn world(kind: Kind, idle: f32) -> World {
        World { kind, power: 0.6, wind: 0.0, cold: false, season: Season::Winter, sun: 20.0, idle, level: 1.0, warm_night: true, cursor: (-5000.0, -5000.0), held: false, snowballs: true }
    }
    fn ledge(id: isize, x: f32) -> Ledge { Ledge { id, x, y: 500.0, w: 600.0, open: vec![true; 100], bar: false } }
    fn run(s: &mut Sim, w: &World, secs: f32) { for _ in 0..(secs * 40.0) as i32 { s.step(0.025, w) } }
    fn lying(s: &Sim) -> f32 { s.drifts.iter().flat_map(|d| &d.h).sum() }

    #[test]
    fn gentle_while_working_fuller_when_idle() {
        let (mut a, mut b) = (Sim::new(1920.0, 1080.0), Sim::new(1920.0, 1080.0));
        run(&mut a, &world(Kind::Snow, 0.0), 60.0);
        run(&mut b, &world(Kind::Snow, 200.0), 60.0);
        assert!(b.bits.len() > a.bits.len() * 3, "{} vs {}", b.bits.len(), a.bits.len());
        assert!(a.frost < 0.01 && b.frost > 0.5);
        run(&mut b, &world(Kind::Snow, 0.0), 6.0); // back to work: calm again soon
        assert!(b.mood < 0.24 && b.frost < 0.02);
    }
    #[test]
    fn snow_gathers_then_falls_when_the_window_closes() {
        let mut s = Sim::new(1920.0, 1080.0);
        s.set_ledges(vec![ledge(1, 300.0)]);
        run(&mut s, &world(Kind::Snow, 200.0), 90.0);
        let snow = lying(&s);
        assert!(snow > 60.0, "{snow}");
        assert!(s.drifts[0].h.iter().all(|h| *h <= 16.0));
        s.set_ledges(vec![ledge(1, 302.0)]); // a nudge keeps most of it
        assert!(lying(&s) > snow * 0.9);
        s.set_ledges(vec![]);
        assert!(s.bits.iter().any(|b| b.what == What::Clump) && lying(&s) == 0.0);
    }
    #[test]
    fn a_snowball_rolls_grows_and_can_be_thrown() {
        let mut s = Sim::new(1920.0, 1080.0);
        let bar = Ledge { id: 9, x: 0.0, y: 1032.0, w: 1920.0, open: vec![true; 320], bar: true };
        s.set_ledges(vec![bar]);
        s.drifts[0].h.fill(2.0);
        let mut w = world(Kind::Clear, 0.0);
        // Neither moving over the taskbar nor dragging something onto it makes a ball.
        for (held, y) in [(false, 1050.0), (true, 600.0), (true, 1050.0)] {
            for i in 0..40 { w.held = held; w.cursor = (400.0 + i as f32 * 8.0, y); s.step(0.02, &w) }
            assert!(s.balls.is_empty() && s.drifts[0].h[100] > 1.0);
        }
        w.held = false;
        s.step(0.02, &w);
        w.held = true;
        let mut sizes = vec![];
        for i in 0..120 {
            w.cursor = (400.0 + i as f32 * 8.0, 1050.0);
            s.step(0.02, &w);
            if i % 40 == 39 { assert_eq!(s.balls.len(), 1); sizes.push(s.balls[0].r()) }
        }
        assert!(sizes[0] > 6.0 && sizes[2] > sizes[0] * 1.3 && sizes[2] < 26.5, "{sizes:?}");
        assert!((s.balls[0].x - w.cursor.0).abs() < 60.0 && s.balls[0].roll.abs() > 3.0);
        assert!(s.drifts[0].h[100] < 0.5 && s.drifts[0].h[300] > 1.0); // only the swept part is bare
        assert!(s.balls[0].grip);
        // Switched off, a press does nothing.
        (w.held, w.snowballs) = (false, false);
        s.step(0.02, &w);
        w.held = true;
        for i in 0..60 { w.cursor = (1500.0 + i as f32 * 5.0, 1050.0); s.step(0.02, &w) }
        assert!(s.balls.is_empty() && s.drifts[0].h[280] > 0.5);
    }
    /// Rolls a ball, then swings the cursor up by `rise` in `secs`, starting and
    /// ending slowly as a hand does, and lets go part of the way through.
    /// Returns how far above the taskbar the ball got and whether it burst.
    fn throw(rise: f32, secs: f32, let_go: f32, fps: f32) -> (f32, bool) {
        let mut s = Sim::new(1536.0, 864.0);
        s.set_ledges(vec![Ledge { id: 9, x: 0.0, y: 816.0, w: 1536.0, open: vec![true; 256], bar: true }]);
        s.drifts[0].h.fill(2.0);
        let (mut w, dt) = (world(Kind::Clear, 0.0), 1.0 / fps);
        w.cursor = (300.0, 840.0);
        s.step(dt, &w);
        w.held = true;
        for _ in 0..(fps as i32) { w.cursor.0 += 420.0 * dt; s.step(dt, &w) }
        assert_eq!(s.balls.len(), 1);
        let (mut high, mut t) = (0f32, 0.0);
        let mut burst = false;
        while t < 4.0 {
            t += dt;
            let k = (t / secs).min(1.0);
            w.cursor.1 = 840.0 - rise * k * k * (3.0 - 2.0 * k);
            w.held = t < secs * let_go;
            s.step(dt, &w);
            match s.balls.first() { Some(b) => high = high.max(816.0 - b.y), None => { burst = true; break } }
        }
        (high, burst)
    }
    #[test]
    fn natural_throws_work() {
        for fps in [30.0, 36.0, 60.0] {
            // (rise, seconds, when released, least height expected)
            for (rise, secs, go, least) in [(300.0, 0.25, 0.6, 350.0), (300.0, 0.25, 1.0, 350.0), (200.0, 0.30, 0.5, 120.0), (120.0, 0.20, 0.5, 120.0), (400.0, 0.70, 0.8, 300.0), (60.0, 0.12, 0.7, 60.0)] {
                let (high, burst) = throw(rise, secs, go, fps);
                assert!(high > least && burst, "rise {rise} in {secs}s at {fps} fps: {high}, burst {burst}");
            }
            // Lifting it a little and lowering it again is not a throw.
            let (high, burst) = throw(50.0, 1.5, 1.0, fps);
            assert!(high < 90.0 && !burst, "{high} {burst}");
        }
    }
    #[test]
    fn three_stacked_balls_make_a_snowman() {
        let mut s = Sim::new(1536.0, 864.0);
        s.set_ledges(vec![Ledge { id: 9, x: 0.0, y: 816.0, w: 1536.0, open: vec![true; 256], bar: true }]);
        let (mut w, dt) = (world(Kind::Snow, 0.0), 1.0 / 36.0);
        // Rolls a ball from `from` for a second, carries it over x = 700 and lets go at height y.
        let mut place = |s: &mut Sim, from: f32, y: Option<f32>| {
            s.drifts[0].h.fill(2.5);
            w.held = false; w.cursor = (from, 840.0); s.step(dt, &w);
            w.held = true;
            for _ in 0..36 { w.cursor.0 += 8.0; s.step(dt, &w) }
            if let Some(y) = y {
                let (x0, n) = (w.cursor.0, 30);
                for i in 1..=n {
                    let k = i as f32 / n as f32; let k = k * k * (3.0 - 2.0 * k);
                    w.cursor = (x0 + (708.0 - x0) * k, 840.0 + (y - 840.0) * (k * 1.6).min(1.0));
                    s.step(dt, &w);
                }
                for _ in 0..8 { s.step(dt, &w) }
            }
            w.held = false;
            for _ in 0..70 { s.step(dt, &w) }
        };
        place(&mut s, 400.0, Some(790.0));
        assert_eq!(s.balls.len(), 1);
        place(&mut s, 900.0, Some(745.0));
        assert_eq!((s.balls.len(), s.balls[0].on.len()), (1, 1));
        assert_eq!(s.balls[0].dress, 0.0);
        place(&mut s, 200.0, Some(690.0));
        assert_eq!((s.balls.len(), s.balls[0].on.len()), (1, 2));
        let b = &s.balls[0];
        assert!(b.dress == 1.0 && (20.0..=27.0).contains(&b.size));
        assert!(b.r() > radius(b.on[0].snow) && b.on[0].snow > b.on[1].snow && b.on[1].y < b.on[0].y && b.on[0].y < b.y);
        // Sweeping past leaves it standing, and a fourth ball breaks on it.
        let x = b.x;
        place(&mut s, 600.0, None);
        assert_eq!(s.balls.iter().filter(|b| b.dress == 1.0 && b.x == x).count(), 1);
        let n = s.balls.len();
        place(&mut s, 1200.0, Some(640.0)); // well clear of the loose ball
        assert_eq!(s.balls.len(), n);
        // It lasts through snow, then melts when the weather turns.
        run(&mut s, &World { held: false, ..world(Kind::Snow, 0.0) }, 300.0);
        assert!(s.balls.iter().any(|b| b.dress == 1.0));
        run(&mut s, &world(Kind::Rain, 0.0), 120.0);
        assert!(s.balls.is_empty());
    }
    #[test]
    fn covered_edges_stay_bare() {
        let mut s = Sim::new(1920.0, 1080.0);
        let mut l = ledge(1, 300.0);
        l.open[50..].fill(false);
        s.set_ledges(vec![l]);
        run(&mut s, &world(Kind::Snow, 200.0), 60.0);
        assert!(s.drifts[0].h[50..].iter().all(|h| *h == 0.0) && lying(&s) > 10.0);
    }
    #[test]
    fn clear_winter_day_lets_the_app_sleep() {
        let mut s = Sim::new(1920.0, 1080.0);
        run(&mut s, &world(Kind::Snow, 0.0), 20.0);
        assert!(!s.quiet(&world(Kind::Clear, 0.0)));
        run(&mut s, &world(Kind::Clear, 0.0), 90.0);
        assert!(s.quiet(&world(Kind::Clear, 0.0)));
    }
}
