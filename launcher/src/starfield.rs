//! Animated night sky drawn behind the launcher window.
//!
//! The sky is made at run time. A small cloud texture holds the Milky Way haze
//! and its dust lanes, and every star is drawn as a shape in screen pixels.
//! Stars stay sharp at any window size or full screen, twinkle clearly, and
//! sway slowly. Shooting stars cross often, in small, medium, and big sizes
//! and in yellow, white, or blue.

use eframe::egui::{
    Color32, ColorImage, CornerRadius, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextureHandle,
    TextureOptions, Vec2,
};
use std::time::Instant;

/// Virtual sky size in world units. A window with this shape shows all of it.
const SKY_W: f32 = 1600.0;
const SKY_H: f32 = 900.0;
const NEBULA_W: usize = 512;
const NEBULA_H: usize = 288;
/// Side of the square round glow texture, in pixels.
const GLOW_TEX: usize = 64;
const STAR_COUNT: usize = 2000;
const BRIGHT_COUNT: usize = 24;
const EDGE_MARGIN: f32 = 24.0;

/// Seconds from one shooting star slot to the next.
const METEOR_CYCLE: f32 = 3.6;
/// Seconds a shooting star takes to cross the sky.
const METEOR_TRAVEL: f32 = 1.1;
/// Longest random wait inside a slot. Kept short so one star ends before the
/// next slot starts.
const METEOR_MAX_DELAY: f32 = 2.0;
/// Line pieces that make up the fading tail.
const METEOR_TAIL_STEPS: usize = 8;

// Milky Way band: center, unit direction along the band, unit normal across it.
const BAND_CX: f32 = 0.45;
const BAND_CY: f32 = 0.53;
const BAND_DX: f32 = 0.688;
const BAND_DY: f32 = -0.726;
const BAND_NX: f32 = 0.726;
const BAND_NY: f32 = 0.688;

const STAR_COLORS: [(u8, u8, u8); 6] = [
    (214, 226, 255), // blue white
    (244, 246, 255), // white
    (255, 255, 255), // pure white
    (255, 236, 200), // pale gold
    (255, 214, 168), // warm
    (188, 208, 255), // cool blue
];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Star {
    /// Position in virtual sky units.
    x: f32,
    y: f32,
    /// Core radius in screen pixels.
    size: f32,
    /// Brightness from 0 to 1.
    alpha: f32,
    color: [u8; 3],
    phase: f32,
    speed: f32,
    /// How much of the brightness comes from the twinkle wave (0 to 1).
    twinkle: f32,
    /// Parallax factor for the slow sway (0 to 1).
    depth: f32,
    /// 0 = small glow, 1 = soft halo, 2 = wide glow and white-hot center.
    flare: u8,
}

impl Star {
    /// Twinkle wave value at time `t`, from 0 (dimmest) to 1 (brightest).
    fn wave_at(&self, t: f32) -> f32 {
        twinkle_wave(t * self.speed + self.phase)
    }
}

/// A small deterministic random number generator (SplitMix64).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix64(self.0)
    }

    /// Uniform value in `[0, 1)`.
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / 16_777_216.0
    }

    fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }
}

fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Twinkle wave from 0 (dimmest) to 1 (brightest). A main wave plus a
/// smaller, faster ripple gives an uneven pulse, not a plain slow fade.
fn twinkle_wave(phase: f32) -> f32 {
    let main = phase.sin();
    let ripple = (phase * 2.7 + 1.1).sin();
    (0.5 + 0.36 * main + 0.14 * ripple).clamp(0.0, 1.0)
}

/// Brightness for a star with base brightness `base` and twinkle depth
/// `depth` at twinkle wave value `wave`.
fn twinkle_alpha(base: f32, depth: f32, wave: f32) -> f32 {
    (base * (1.0 - depth + depth * wave)).clamp(0.0, 1.0)
}

/// The night sky, created once at launcher start.
pub struct Starfield {
    stars: Vec<Star>,
    nebula: TextureHandle,
    glow: TextureHandle,
    start: Instant,
}

impl Starfield {
    /// Build the star list and the Milky Way cloud texture.
    pub fn new(ctx: &eframe::egui::Context) -> Self {
        Self {
            stars: build_stars(),
            nebula: build_nebula_texture(ctx),
            glow: build_glow_texture(ctx),
            start: Instant::now(),
        }
    }

    /// Draw the sky inside `rect`. Call this on the background layer, before
    /// the panels of the window are painted.
    pub fn paint(&self, painter: &Painter, rect: Rect) {
        self.paint_at(painter, rect, self.start.elapsed().as_secs_f32());
    }

    /// Draw the sky for a given animation time, in seconds.
    fn paint_at(&self, painter: &Painter, rect: Rect, t: f32) {
        painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(4, 5, 10));

        // The cloud texture covers the whole virtual sky and is drawn soft.
        let scale = sky_scale(rect);
        let world = Rect::from_center_size(rect.center(), Vec2::new(SKY_W * scale, SKY_H * scale));
        painter.image(
            self.nebula.id(),
            world,
            Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );

        // Slow sway: two waves of different lengths, so it never jumps.
        let drift = Vec2::new(
            (t * 0.031).sin() * 11.0 + (t * 0.011 + 1.3).sin() * 6.0,
            (t * 0.023 + 0.6).cos() * 5.0,
        );
        // All star glows go into one mesh, so every glow picture is drawn in
        // one draw call instead of one draw call for each glowing star.
        let clip = rect.expand(26.0);
        let mut glows = Mesh::with_texture(self.glow.id());
        for star in &self.stars {
            let pos = star_screen_pos(rect, scale, drift, star);
            if clip.contains(pos) {
                let wave = star.wave_at(t);
                let alpha = twinkle_alpha(star.alpha, star.twinkle, wave);
                add_star_glow(&mut glows, pos, star, alpha, wave);
            }
        }
        if !glows.is_empty() {
            painter.add(Shape::mesh(glows));
        }
        // The glow layer sits under every round core.
        for star in &self.stars {
            let pos = star_screen_pos(rect, scale, drift, star);
            if clip.contains(pos) {
                let wave = star.wave_at(t);
                let alpha = twinkle_alpha(star.alpha, star.twinkle, wave);
                paint_star_core(painter, pos, star, alpha, wave);
            }
        }

        Self::paint_shooting_star(painter, rect, scale, t);
    }

    /// Draw the shooting star in flight at time `t`, if there is one.
    fn paint_shooting_star(painter: &Painter, rect: Rect, scale: f32, t: f32) {
        let Some((meteor, progress)) = active_meteor(t) else {
            return;
        };
        let head_world = meteor.start + meteor.dir * (meteor.length * progress);
        let head = sky_to_screen(rect, scale, head_world);
        // Fade out near the window edge instead of vanishing at full glow.
        let margin = 28.0;
        if !rect.expand(margin).contains(head) {
            return;
        }
        let edge = (head.x - rect.left())
            .min(rect.right() - head.x)
            .min(head.y - rect.top())
            .min(rect.bottom() - head.y);
        let edge_fade = (edge / margin).clamp(0.0, 1.0);
        if edge_fade <= 0.0 {
            return;
        }

        let profile = meteor.size.profile();
        let tail_world = head_world - meteor.dir * (meteor.length * profile.tail);
        let tail = sky_to_screen(rect, scale, tail_world);
        let fade = (progress * std::f32::consts::PI).sin().clamp(0.0, 1.0).powf(0.6)
            * profile.brightness
            * edge_fade;

        // Tail: thin and dim at the back, thicker and brighter near the head.
        let (tr, tg, tb) = meteor.color.trail();
        let (base_width, tip_width) = profile.stroke;
        for step in 0..METEOR_TAIL_STEPS {
            let a = step as f32 / (METEOR_TAIL_STEPS - 1) as f32;
            let from = tail + (head - tail) * (a - 0.14).max(0.0);
            let to = tail + (head - tail) * a;
            let strength = fade * (0.08 + 0.62 * a);
            painter.line_segment(
                [from, to],
                Stroke::new(base_width + tip_width * a, rgba(tr, tg, tb, 190.0 * strength)),
            );
        }

        // Glow and bright core at the head.
        let (gr, gg, gb) = meteor.color.glow();
        painter.circle_filled(head, profile.halo, rgba(gr, gg, gb, 40.0 * fade));
        painter.circle_filled(head, profile.halo * 0.55, rgba(gr, gg, gb, 65.0 * fade));
        let (cr, cg, cb) = meteor.color.core();
        painter.circle_filled(head, profile.head, rgba(cr, cg, cb, 250.0 * fade));
    }
}

/// Size class of a shooting star: small, medium, or big.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MeteorSize {
    Small,
    Medium,
    Big,
}

impl MeteorSize {
    const ALL: [MeteorSize; 3] = [Self::Small, Self::Medium, Self::Big];

    const fn index(self) -> usize {
        match self {
            Self::Small => 0,
            Self::Medium => 1,
            Self::Big => 2,
        }
    }

    fn pick(rng: &mut Rng) -> Self {
        Self::ALL[(rng.next() % Self::ALL.len() as u64) as usize]
    }

    fn profile(self) -> &'static MeteorProfile {
        &METEOR_PROFILES[self.index()]
    }
}

/// How one size of shooting star is drawn. Tune a size here.
#[derive(Clone, Copy, Debug, PartialEq)]
struct MeteorProfile {
    size: MeteorSize,
    /// Shortest and longest path across the sky, in virtual sky units.
    length: (f32, f32),
    /// Share of the path that forms the visible tail.
    tail: f32,
    /// Radius of the bright head in screen pixels.
    head: f32,
    /// Radius of the glow around the head in screen pixels.
    halo: f32,
    /// Stroke width at the tail end (first value) and at the head end (second).
    stroke: (f32, f32),
    /// Peak brightness from 0 to 1.
    brightness: f32,
}

const METEOR_PROFILES: [MeteorProfile; 3] = [
    MeteorProfile {
        size: MeteorSize::Small,
        length: (144.0, 192.0),
        tail: 0.40,
        head: 1.56,
        halo: 4.56,
        stroke: (0.84, 0.96),
        brightness: 0.74,
    },
    MeteorProfile {
        size: MeteorSize::Medium,
        length: (228.0, 300.0),
        tail: 0.42,
        head: 2.28,
        halo: 6.36,
        stroke: (1.26, 1.14),
        brightness: 0.84,
    },
    MeteorProfile {
        size: MeteorSize::Big,
        length: (336.0, 432.0),
        tail: 0.46,
        head: 3.24,
        halo: 9.12,
        stroke: (1.8, 1.56),
        brightness: 0.95,
    },
];

/// Colour of a shooting star: yellow, white, or blue. No other colours are used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MeteorColor {
    Yellow,
    White,
    Blue,
}

impl MeteorColor {
    const ALL: [MeteorColor; 3] = [Self::Yellow, Self::White, Self::Blue];

    #[cfg(test)]
    const fn index(self) -> usize {
        match self {
            Self::Yellow => 0,
            Self::White => 1,
            Self::Blue => 2,
        }
    }

    fn pick(rng: &mut Rng) -> Self {
        Self::ALL[(rng.next() % Self::ALL.len() as u64) as usize]
    }

    /// Colour of the tail.
    fn trail(self) -> (u8, u8, u8) {
        match self {
            Self::Yellow => (255, 226, 120),
            Self::White => (244, 248, 255),
            Self::Blue => (128, 186, 255),
        }
    }

    /// Colour of the soft glow around the head.
    fn glow(self) -> (u8, u8, u8) {
        match self {
            Self::Yellow => (255, 214, 96),
            Self::White => (226, 236, 255),
            Self::Blue => (104, 168, 255),
        }
    }

    /// Colour of the bright core at the head.
    fn core(self) -> (u8, u8, u8) {
        match self {
            Self::Yellow => (255, 248, 196),
            Self::White => (255, 255, 255),
            Self::Blue => (206, 230, 255),
        }
    }
}

/// One shooting star slot: when it starts, where it goes, its size and colour.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Meteor {
    /// Seconds after the slot starts before the star appears.
    delay: f32,
    /// Start point in virtual sky units.
    start: Vec2,
    /// Unit heading.
    dir: Vec2,
    /// Full path length in virtual sky units.
    length: f32,
    size: MeteorSize,
    color: MeteorColor,
}

/// Pick the shooting star for a slot. The same slot always gives the same star.
fn meteor_for_cycle(cycle: u64) -> Meteor {
    let mut rng = Rng::new(mix64(cycle ^ 0x51A7_C0DE));
    let delay = rng.range(0.0, METEOR_MAX_DELAY);
    let start = Vec2::new(
        SKY_W * rng.range(0.18, 0.82),
        SKY_H * rng.range(0.06, 0.42),
    );
    let angle = rng.range(0.35, 0.75) * std::f32::consts::PI;
    let dir = Vec2::new(angle.cos(), angle.sin());
    let size = MeteorSize::pick(&mut rng);
    let color = MeteorColor::pick(&mut rng);
    let length = rng.range(size.profile().length.0, size.profile().length.1);
    Meteor {
        delay,
        start,
        dir,
        length,
        size,
        color,
    }
}

/// The shooting star on screen at time `t`, with its progress from 0 to 1.
fn active_meteor(t: f32) -> Option<(Meteor, f32)> {
    let cycle = (t / METEOR_CYCLE).floor();
    let local = t - cycle * METEOR_CYCLE;
    let meteor = meteor_for_cycle(cycle.max(0.0) as u64);
    let u = local - meteor.delay;
    if !(0.0..METEOR_TRAVEL).contains(&u) {
        return None;
    }
    Some((meteor, u / METEOR_TRAVEL))
}

fn rgba(r: u8, g: u8, b: u8, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, alpha.clamp(0.0, 255.0) as u8)
}

/// Screen position of a star with the slow sway offset applied.
fn star_screen_pos(rect: Rect, scale: f32, drift: Vec2, star: &Star) -> Pos2 {
    let world_pos = Vec2::new(
        star.x + drift.x * star.depth,
        star.y + drift.y * star.depth,
    );
    sky_to_screen(rect, scale, world_pos)
}

/// Size of the glow picture (in star sizes) and its peak strength for a
/// star class. Every star glows; brighter stars get a wider, stronger glow.
fn glow_profile(flare: u8) -> (f32, f32) {
    match flare {
        0 => (3.0, 0.12),
        1 => (5.0, 0.27),
        _ => (7.9, 0.53),
    }
}

/// How much every part of a star is scaled at twinkle wave value `wave`
/// (0 to 1): bigger at the peak of the pulse, smaller at the low point.
fn star_swell(wave: f32) -> f32 {
    0.86 + 0.28 * wave
}

/// Add one star's smooth round glow from the glow texture as a quad in the
/// shared glow mesh, tinted to the star's colour. No lines are drawn.
fn add_star_glow(mesh: &mut Mesh, pos: Pos2, star: &Star, alpha: f32, wave: f32) {
    if alpha <= 0.01 {
        return;
    }
    let [r, g, b] = star.color;
    let (glow_radius, glow_strength) = glow_profile(star.flare);
    let radius = star.size * glow_radius * star_swell(wave);
    mesh.add_rect_with_uv(
        Rect::from_center_size(pos, Vec2::splat(radius * 2.0)),
        Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
        rgba(r, g, b, 255.0 * glow_strength * alpha),
    );
}

/// Draw one star's sharp round core, with a white-hot center on bright
/// stars. No lines are drawn.
fn paint_star_core(painter: &Painter, pos: Pos2, star: &Star, alpha: f32, wave: f32) {
    if alpha <= 0.01 {
        return;
    }
    let [r, g, b] = star.color;
    let swell = star_swell(wave);
    painter.circle_filled(pos, star.size * swell, rgba(r, g, b, 255.0 * alpha));
    if star.flare >= 2 {
        // White-hot center of a bright star.
        painter.circle_filled(
            pos,
            star.size * 0.55 * swell,
            rgba(255, 255, 255, 255.0 * alpha),
        );
    }
}

/// Scale that makes the virtual sky cover a window of `rect`.
fn sky_scale(rect: Rect) -> f32 {
    (rect.width() / SKY_W).max(rect.height() / SKY_H).max(0.0001)
}

/// Map a point in virtual sky units to window pixels.
fn sky_to_screen(rect: Rect, scale: f32, point: Vec2) -> Pos2 {
    Pos2::new(
        rect.center().x + (point.x - SKY_W * 0.5) * scale,
        rect.center().y + (point.y - SKY_H * 0.5) * scale,
    )
}

fn pick_color(rng: &mut Rng, bright: bool) -> [u8; 3] {
    let table: &[(u8, u8, u8)] = if bright {
        &[
            (255, 226, 174),
            (194, 214, 255),
            (255, 246, 232),
            (255, 210, 158),
            (176, 202, 255),
        ]
    } else {
        &STAR_COLORS
    };
    let (r, g, b) = table[(rng.next() % table.len() as u64) as usize];
    [r, g, b]
}

/// Build the fixed star list. The same seed always gives the same sky.
fn build_stars() -> Vec<Star> {
    let mut rng = Rng::new(0x4E4F_4952_534B_5931); // "NOIRSKY1"
    let mut stars = Vec::with_capacity(STAR_COUNT + BRIGHT_COUNT);
    let tau = std::f32::consts::TAU;
    let margin_u = EDGE_MARGIN / SKY_W;
    let margin_v = EDGE_MARGIN / SKY_H;

    // Dense field: two thirds over the whole sky, one third near the band.
    for index in 0..STAR_COUNT {
        let (x, y) = if index % 3 == 0 {
            // Scatter around the Milky Way band, denser near its center line.
            loop {
                let s = rng.range(-0.62, 0.62);
                let t = (rng.unit() + rng.unit() + rng.unit() - 1.5) * 0.17;
                let u = BAND_CX + s * BAND_DX + t * BAND_NX;
                let v = BAND_CY + s * BAND_DY + t * BAND_NY;
                if (-margin_u..=1.0 + margin_u).contains(&u)
                    && (-margin_v..=1.0 + margin_v).contains(&v)
                {
                    break (u * SKY_W, v * SKY_H);
                }
            }
        } else {
            (
                rng.range(-EDGE_MARGIN, SKY_W + EDGE_MARGIN),
                rng.range(-EDGE_MARGIN, SKY_H + EDGE_MARGIN),
            )
        };
        let roll = rng.unit();
        // Faint stars twinkle the most; bigger ones pulse less and slower.
        let (size, alpha, halo, twinkle, speed) = if roll > 0.955 {
            (
                rng.range(1.05, 1.5),
                rng.range(0.66, 0.95),
                1,
                rng.range(0.36, 0.55),
                rng.range(0.9, 2.4),
            )
        } else if roll > 0.68 {
            (
                rng.range(0.8, 1.1),
                rng.range(0.46, 0.82),
                0,
                rng.range(0.45, 0.65),
                rng.range(1.0, 3.0),
            )
        } else {
            (
                rng.range(0.52, 0.8),
                rng.range(0.28, 0.62),
                0,
                rng.range(0.55, 0.80),
                rng.range(1.2, 3.8),
            )
        };
        stars.push(Star {
            x,
            y,
            size,
            alpha,
            color: pick_color(&mut rng, false),
            phase: rng.range(0.0, tau),
            speed,
            twinkle,
            depth: rng.range(0.55, 1.0),
            flare: halo,
        });
    }

    // A few bright stars with wide soft glows and white-hot centers.
    for _ in 0..BRIGHT_COUNT {
        stars.push(Star {
            x: rng.range(EDGE_MARGIN, SKY_W - EDGE_MARGIN),
            y: rng.range(EDGE_MARGIN, SKY_H - EDGE_MARGIN),
            size: rng.range(1.6, 2.3),
            alpha: rng.range(0.86, 1.0),
            color: pick_color(&mut rng, true),
            phase: rng.range(0.0, tau),
            speed: rng.range(0.9, 2.2),
            twinkle: rng.range(0.30, 0.45),
            depth: rng.range(0.55, 1.0),
            flare: 2,
        });
    }
    stars
}

fn build_nebula_texture(ctx: &eframe::egui::Context) -> TextureHandle {
    let pixels = nebula_pixels(NEBULA_W, NEBULA_H);
    let image = ColorImage::from_rgba_unmultiplied([NEBULA_W, NEBULA_H], &pixels);
    ctx.load_texture("noir-starfield-nebula", image, TextureOptions::LINEAR)
}

fn build_glow_texture(ctx: &eframe::egui::Context) -> TextureHandle {
    let pixels = glow_pixels(GLOW_TEX);
    let image = ColorImage::from_rgba_unmultiplied([GLOW_TEX, GLOW_TEX], &pixels);
    ctx.load_texture("noir-starfield-glow", image, TextureOptions::LINEAR)
}

/// Make the round glow texture: white, with alpha that falls off smoothly
/// from the center to zero at the rim. Straight RGBA rows, top row first.
fn glow_pixels(size: usize) -> Vec<u8> {
    let mut pixels = vec![0u8; size * size * 4];
    let center = (size as f32 - 1.0) * 0.5;
    for py in 0..size {
        for px in 0..size {
            let dx = (px as f32 - center) / center;
            let dy = (py as f32 - center) / center;
            let d = (dx * dx + dy * dy).sqrt().clamp(0.0, 1.0);
            let a = (1.0 - d).powf(2.0);
            let i = (py * size + px) * 4;
            pixels[i] = 255;
            pixels[i + 1] = 255;
            pixels[i + 2] = 255;
            pixels[i + 3] = (a * 255.0).round() as u8;
        }
    }
    pixels
}

/// Make the Milky Way cloud texture: straight RGBA rows, top row first.
fn nebula_pixels(width: usize, height: usize) -> Vec<u8> {
    let mut pixels = vec![0u8; width * height * 4];
    let w = width as f32;
    let h = height as f32;
    for py in 0..height {
        let v = (py as f32 + 0.5) / h;
        for px in 0..width {
            let u = (px as f32 + 0.5) / w;
            // Position relative to the Milky Way band, warped so it wanders.
            let sx = u - BAND_CX;
            let sy = v - BAND_CY;
            let s = sx * BAND_DX + sy * BAND_DY;
            let warp = (fbm(u * 3.4, v * 3.4, 4, 17) - 0.5) * 0.2
                + (fbm(u * 8.0, v * 8.0, 3, 41) - 0.5) * 0.06;
            let t = sx * BAND_NX + sy * BAND_NY + warp;
            let across = (-(t / 0.16) * (t / 0.16)).exp();
            let along = (-(s / 0.5) * (s / 0.5)).exp();
            let belt = across * along;

            let clouds = fbm(u * 5.5, v * 5.5, 5, 7);
            let detail = fbm(u * 16.0, v * 16.0, 4, 23);
            let glow = fbm(u * 2.1, v * 2.1, 3, 91);
            let cloud = smooth_step((clouds * 0.72 + detail * 0.28 - 0.2) / 0.56);

            // Dark dust lanes cut through the bright belt.
            let lane = (-((t - 0.024 - 0.03 * (s * 21.0).sin()) / 0.05).powi(2)).exp();
            let dust = lane * (0.35 + 0.65 * fbm(u * 9.0, v * 9.0, 3, 67));
            let belt = belt * (1.0 - 0.55 * dust);

            let mut haze = belt * (0.38 + 1.05 * cloud);
            haze += (glow - 0.42).max(0.0) * 0.24;
            // Fade to zero at the frame edges so a crop never shows a seam.
            let edge = smooth_step(u / 0.14)
                * smooth_step((1.0 - u) / 0.14)
                * smooth_step(v / 0.14)
                * smooth_step((1.0 - v) / 0.14);
            let b = (haze * edge).clamp(0.0, 1.0);

            let warm = (cloud * belt).clamp(0.0, 1.0);
            let shade = 0.6 + 0.4 * b;
            let r = ((100.0 + 70.0 * warm) * shade).min(255.0);
            let g = ((118.0 + 46.0 * warm) * shade).min(255.0);
            let bl = ((168.0 + 8.0 * warm) * shade).min(255.0);
            let i = (py * width + px) * 4;
            pixels[i] = r as u8;
            pixels[i + 1] = g as u8;
            pixels[i + 2] = bl as u8;
            pixels[i + 3] = (b * 240.0).min(255.0) as u8;
        }
    }
    pixels
}

fn smooth_step(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Hash two grid points and a seed to a value in `[0, 1)`.
fn noise_hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x27D4_EB2D)
        ^ (y as u32).wrapping_mul(0x1656_67B1)
        ^ seed.wrapping_mul(0x9E37_79B9);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    (h >> 8) as f32 / 16_777_216.0
}

/// Smooth value noise on a unit grid.
fn value_noise(x: f32, y: f32, seed: u32) -> f32 {
    let xf = x.floor();
    let yf = y.floor();
    let tx = smooth_step(x - xf);
    let ty = smooth_step(y - yf);
    let xi = xf as i32;
    let yi = yf as i32;
    let top = lerp(
        noise_hash(xi, yi, seed),
        noise_hash(xi + 1, yi, seed),
        tx,
    );
    let bottom = lerp(
        noise_hash(xi, yi + 1, seed),
        noise_hash(xi + 1, yi + 1, seed),
        tx,
    );
    lerp(top, bottom, ty)
}

fn fbm(x: f32, y: f32, octaves: u32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut norm = 0.0;
    for octave in 0..octaves {
        sum += amp * value_noise(x * freq, y * freq, seed.wrapping_add(octave * 1013));
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / norm
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Paint one star headless on a 200x200 layer: its glow quad in a mesh
    /// (when it has light) followed by its round core dots.
    fn paint_star_headless(
        star: &Star,
        alpha: f32,
        wave: f32,
        glow: eframe::egui::TextureId,
    ) -> Vec<eframe::egui::epaint::ClippedShape> {
        let ctx = eframe::egui::Context::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(200.0, 200.0));
        let input = eframe::egui::RawInput {
            screen_rect: Some(rect),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            let painter = ctx.layer_painter(eframe::egui::LayerId::background());
            let pos = Pos2::new(100.0, 100.0);
            let mut glows = Mesh::with_texture(glow);
            add_star_glow(&mut glows, pos, star, alpha, wave);
            if !glows.is_empty() {
                painter.add(Shape::mesh(glows));
            }
            paint_star_core(&painter, pos, star, alpha, wave);
        });
        output.shapes
    }

    #[test]
    fn star_list_is_stable_and_inside_the_sky() {
        let first = build_stars();
        let second = build_stars();
        assert_eq!(first.len(), STAR_COUNT + BRIGHT_COUNT);
        assert_eq!(first, second);
        let low = -(EDGE_MARGIN + 1.0);
        for star in &first {
            assert!((low..=SKY_W - low).contains(&star.x));
            assert!((low..=SKY_H - low).contains(&star.y));
            assert!(star.size > 0.0 && star.alpha > 0.0 && star.alpha <= 1.0);
        }
        assert_eq!(first.iter().filter(|star| star.flare >= 2).count(), BRIGHT_COUNT);
        assert!(first.iter().filter(|star| star.flare == 1).count() > 10);
    }

    #[test]
    fn twinkle_wave_moves_smoothly_from_dim_to_bright() {
        let mut low = f32::INFINITY;
        let mut high = f32::NEG_INFINITY;
        let mut previous = twinkle_wave(0.0);
        for step in 0..20_000 {
            let phase = step as f32 * 0.005;
            let value = twinkle_wave(phase);
            assert!((0.0..=1.0).contains(&value));
            assert!(
                (value - previous).abs() < 0.02,
                "wave jumped at phase {phase}"
            );
            previous = value;
            low = low.min(value);
            high = high.max(value);
        }
        assert!(low < 0.08, "wave only falls to {low}");
        assert!(high > 0.92, "wave only rises to {high}");
    }

    #[test]
    fn every_star_twinkles_clearly() {
        let stars = build_stars();
        let tau = std::f32::consts::TAU;
        for (index, star) in stars.iter().enumerate() {
            assert!(
                (0.30..=0.80).contains(&star.twinkle),
                "star {index} twinkle depth {}",
                star.twinkle
            );
            let period = tau / star.speed;
            assert!(
                (1.5..=7.5).contains(&period),
                "star {index} twinkle period {period} s"
            );
            let mut low = f32::INFINITY;
            let mut high = 0.0_f32;
            for step in 0..1000 {
                let wave = star.wave_at(step as f32 * 0.04);
                let alpha = twinkle_alpha(star.alpha, star.twinkle, wave);
                assert!((0.0..=1.0).contains(&alpha));
                low = low.min(alpha);
                high = high.max(alpha);
            }
            // In 40 seconds every star must swing by at least a fifth of its
            // full light and dip to half its twinkle depth or lower.
            assert!(
                high - low >= 0.20 * star.alpha,
                "star {index} only swings {} of {}",
                high - low,
                star.alpha
            );
            assert!(
                low <= star.alpha * (1.0 - 0.5 * star.twinkle),
                "star {index} never dips low enough: {low} of {}",
                star.alpha
            );
        }
    }

    #[test]
    fn twinkle_swells_and_brightens_the_drawn_star() {
        let glow = Starfield::new(&eframe::egui::Context::default()).glow.id();
        let bright = Star {
            x: 100.0,
            y: 100.0,
            size: 2.0,
            alpha: 1.0,
            color: [255, 255, 255],
            phase: 0.0,
            speed: 1.0,
            twinkle: 0.4,
            depth: 1.0,
            flare: 2,
        };
        let halo = Star { flare: 1, ..bright };
        let plain = Star {
            flare: 0,
            size: 0.7,
            alpha: 0.7,
            twinkle: 0.6,
            ..bright
        };
        // Draw one star at a given wave and return its shape count, the sum
        // of its extents (circle radii and half of each glow picture width),
        // and its total light (circle fill alpha and glow tint alpha). Only
        // round dots and glow pictures are allowed.
        let draw = |star: &Star, wave: f32| -> (usize, f32, f32) {
            let alpha = twinkle_alpha(star.alpha, star.twinkle, wave);
            let shapes = paint_star_headless(star, alpha, wave, glow);
            let mut extent = 0.0;
            let mut light = 0.0;
            for clipped in &shapes {
                match &clipped.shape {
                    eframe::egui::Shape::Circle(circle) => {
                        extent += circle.radius;
                        light += circle.fill.a() as f32;
                    }
                    eframe::egui::Shape::Mesh(mesh) => {
                        assert_eq!(mesh.texture_id, glow);
                        extent += mesh.calc_bounds().width() * 0.5;
                        light += mesh.vertices[0].color.a() as f32;
                    }
                    _ => panic!("a star drew a shape that is not a round dot or glow"),
                }
            }
            (shapes.len(), extent, light)
        };

        for (star, shapes) in [(&bright, 3), (&halo, 2), (&plain, 2)] {
            let (low_count, low_extent, low_light) = draw(star, 0.0);
            let (high_count, high_extent, high_light) = draw(star, 1.0);
            assert_eq!(low_count, shapes);
            assert_eq!(high_count, shapes);
            assert!(
                high_extent > low_extent * 1.2,
                "wave 1 extent {high_extent} vs wave 0 {low_extent}"
            );
            assert!(
                high_light > low_light * 1.2,
                "wave 1 light {high_light} vs wave 0 {low_light}"
            );
        }
    }

    #[test]
    fn stars_are_drawn_as_round_dots_without_lines() {
        let ctx = eframe::egui::Context::default();
        let sky = Starfield::new(&ctx);
        let glow = sky.glow.id();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 400.0));
        let stars = build_stars();
        // Round dots for each flare class: dot, dot + glow, and bright dot +
        // glow + white-hot center. All glows share one picture and one mesh.
        for (flare, dots_per_star) in [(0u8, 1usize), (1, 1), (2, 2)] {
            let count = stars.iter().filter(|star| star.flare == flare).count();
            assert!(count > 0, "no stars with flare {flare}");
            let input = eframe::egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                let painter = ctx.layer_painter(eframe::egui::LayerId::background());
                let wave = 0.85;
                let pos = Pos2::new(200.0, 200.0);
                let mut glows = Mesh::with_texture(glow);
                for star in stars.iter().filter(|star| star.flare == flare) {
                    let alpha = twinkle_alpha(star.alpha, star.twinkle, wave);
                    add_star_glow(&mut glows, pos, star, alpha, wave);
                }
                painter.add(Shape::mesh(glows));
                for star in stars.iter().filter(|star| star.flare == flare) {
                    let alpha = twinkle_alpha(star.alpha, star.twinkle, wave);
                    paint_star_core(&painter, pos, star, alpha, wave);
                }
            });
            let mut dots = 0usize;
            let mut meshes = 0usize;
            for clipped in &output.shapes {
                match &clipped.shape {
                    eframe::egui::Shape::Circle(_) => dots += 1,
                    eframe::egui::Shape::Mesh(mesh) => {
                        assert_eq!(mesh.texture_id, glow);
                        assert_eq!(mesh.vertices.len(), count * 4, "flare {flare}");
                        assert_eq!(mesh.indices.len(), count * 6, "flare {flare}");
                        meshes += 1;
                    }
                    _ => {
                        panic!("a flare {flare} star drew a shape that is not a round dot or glow")
                    }
                }
            }
            assert_eq!(dots, count * dots_per_star, "flare {flare}");
            assert_eq!(meshes, 1, "flare {flare}: all star glows share one mesh");
            assert_eq!(output.shapes.len(), dots + meshes, "flare {flare}");
        }
    }

    #[test]
    fn every_star_glows_and_brighter_stars_glow_more() {
        let glow = Starfield::new(&eframe::egui::Context::default()).glow.id();
        let base = Star {
            x: 100.0,
            y: 100.0,
            size: 1.5,
            alpha: 0.8,
            color: [255, 255, 255],
            phase: 0.0,
            speed: 1.0,
            twinkle: 0.4,
            depth: 1.0,
            flare: 0,
        };
        // Glow picture width and tint alpha for one star at mid twinkle.
        let glow_of = |flare: u8| -> (f32, f32) {
            let star = Star { flare, ..base };
            let wave = 0.5;
            let alpha = twinkle_alpha(star.alpha, star.twinkle, wave);
            let shapes = paint_star_headless(&star, alpha, wave, glow);
            let mut found = None;
            for clipped in &shapes {
                if let eframe::egui::Shape::Mesh(mesh) = &clipped.shape {
                    assert_eq!(mesh.texture_id, glow);
                    found = Some((mesh.calc_bounds().width(), mesh.vertices[0].color.a() as f32));
                }
            }
            found.unwrap_or_else(|| panic!("flare {flare} star drew no glow"))
        };
        let plain = glow_of(0);
        let halo = glow_of(1);
        let bright = glow_of(2);
        assert!(
            plain.0 > 0.0 && plain.1 > 0.0,
            "plain star glow {plain:?}"
        );
        assert!(
            plain.0 < halo.0 && halo.0 < bright.0,
            "glow sizes {plain:?} {halo:?} {bright:?}"
        );
        assert!(
            plain.1 < halo.1 && halo.1 < bright.1,
            "glow strengths {plain:?} {halo:?} {bright:?}"
        );
    }

    #[test]
    fn glow_texture_is_round_smooth_and_clear_at_the_rim() {
        let size = GLOW_TEX;
        let pixels = glow_pixels(size);
        assert_eq!(pixels.len(), size * size * 4);
        let alpha_at = |x: usize, y: usize| pixels[(y * size + x) * 4 + 3];
        let mid = size / 2;
        let center = alpha_at(mid, mid);
        assert!(center >= 240, "glow center alpha {center}");
        // Clear at the rim, so the glow picture has no square edge.
        for i in 0..size {
            assert_eq!(alpha_at(i, 0), 0);
            assert_eq!(alpha_at(i, size - 1), 0);
            assert_eq!(alpha_at(0, i), 0);
            assert_eq!(alpha_at(size - 1, i), 0);
        }
        // Smooth, round falloff: alpha only drops as the radius grows, never
        // in a big step, and mirrors on both axes.
        let mut last = center;
        for step in 0..mid {
            let value = alpha_at(mid + step, mid);
            assert!(value <= last, "glow rises at radius {step}");
            assert!(last - value <= 24, "glow drops too fast at radius {step}");
            assert_eq!(value, alpha_at(mid - 1 - step, mid));
            assert_eq!(value, alpha_at(mid, mid + step));
            assert_eq!(value, alpha_at(mid, mid - 1 - step));
            last = value;
        }
        assert_eq!(last, 0);
    }

    #[test]
    fn nebula_has_a_soft_diagonal_band() {
        let (w, h) = (96, 54);
        let pixels = nebula_pixels(w, h);
        assert_eq!(pixels.len(), w * h * 4);
        let alpha_at = |x: usize, y: usize| pixels[(y * w + x) * 4 + 3];
        // The band runs through the middle; the far corners stay dark.
        let mut peak = 0u8;
        for y in (h * 42 / 100)..(h * 64 / 100) {
            for x in (w * 34 / 100)..(w * 56 / 100) {
                peak = peak.max(alpha_at(x, y));
            }
        }
        assert!(peak > 80, "band peak alpha {peak}");
        assert!(alpha_at(0, 0) < 10);
        assert!(alpha_at(w - 1, h - 1) < 10);
        let lit = pixels.chunks_exact(4).filter(|p| p[3] > 40).count();
        assert!(lit > 0 && lit < w * h / 2);
    }

    #[test]
    fn starfield_paints_and_animates_headless() {
        let ctx = eframe::egui::Context::default();
        let sky = Starfield::new(&ctx);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1120.0, 720.0));
        let frame = |time: f32| -> (usize, bool, String) {
            let input = eframe::egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                let painter = ctx.layer_painter(eframe::egui::LayerId::background());
                sky.paint_at(&painter, ctx.screen_rect(), time);
            });
            (
                output.shapes.len(),
                !output.textures_delta.set.is_empty(),
                format!("{:?}", output.shapes),
            )
        };
        let (first_count, uploaded, first) = frame(0.0);
        assert!(first_count > 1000, "only {first_count} shapes");
        assert!(uploaded, "the cloud texture uploads on the first frame");
        let (second_count, _, later) = frame(3.0);
        assert!(second_count > 1000);
        assert_ne!(first, later, "stars should twinkle and sway over time");
    }

    #[test]
    fn sky_mapping_covers_the_window() {
        let rect = Rect::from_min_size(Pos2::new(20.0, 10.0), Vec2::new(1120.0, 720.0));
        let scale = sky_scale(rect);
        assert!((scale - 0.8).abs() < 1e-6);
        // The center of the sky lands at the center of the window.
        let center = sky_to_screen(rect, scale, Vec2::new(SKY_W * 0.5, SKY_H * 0.5));
        assert!((center - rect.center()).length() < 1e-4);
        // Wider than 16:9: height fills the window, the sides are cropped.
        let wide = Rect::from_min_size(Pos2::ZERO, Vec2::new(2000.0, 800.0));
        let wide_scale = sky_scale(wide);
        assert!((wide_scale - 2000.0 / SKY_W).abs() < 1e-6);
        let top_left = sky_to_screen(wide, wide_scale, Vec2::new(0.0, 0.0));
        let bottom_right = sky_to_screen(wide, wide_scale, Vec2::new(SKY_W, SKY_H));
        assert!(top_left.x <= wide.left() && top_left.y <= wide.top());
        assert!(bottom_right.x >= wide.right() && bottom_right.y >= wide.bottom());
    }

    #[test]
    fn shooting_stars_come_often_and_never_overlap() {
        // Each slot gives one star, and it ends before the next slot starts.
        assert!(METEOR_MAX_DELAY + METEOR_TRAVEL <= METEOR_CYCLE);
        assert!(METEOR_CYCLE <= 4.0, "gap of {} s is too long", METEOR_CYCLE);
        let mut previous_end = f32::NEG_INFINITY;
        let mut in_first_minute = 0;
        for cycle in 0..60u64 {
            let meteor = meteor_for_cycle(cycle);
            assert!((0.0..=METEOR_MAX_DELAY).contains(&meteor.delay));
            let start = cycle as f32 * METEOR_CYCLE + meteor.delay;
            let end = start + METEOR_TRAVEL;
            assert!(start >= previous_end, "two stars overlap at slot {cycle}");
            previous_end = end;
            if start < 60.0 {
                in_first_minute += 1;
            }
        }
        // The old sky showed about 4 stars a minute.
        assert!(in_first_minute >= 12, "only {in_first_minute} stars a minute");
    }

    #[test]
    fn active_meteor_is_in_flight_only_inside_its_slot() {
        for cycle in 0..40u64 {
            let meteor = meteor_for_cycle(cycle);
            let base = cycle as f32 * METEOR_CYCLE;
            let start = base + meteor.delay;
            let (found, progress) = active_meteor(start + METEOR_TRAVEL * 0.5)
                .unwrap_or_else(|| panic!("slot {cycle} has no star mid-flight"));
            assert_eq!(found, meteor);
            assert!((progress - 0.5).abs() < 1e-4);
            assert!(active_meteor(start + METEOR_TRAVEL + 0.001).is_none());
            if meteor.delay >= 0.02 {
                assert!(active_meteor(start - 0.01).is_none());
            }
        }
    }

    #[test]
    fn shooting_stars_have_three_sizes_and_three_colours() {
        // Small, medium, and big differ in every part of the drawing.
        for pair in METEOR_PROFILES.windows(2) {
            let (smaller, bigger) = (&pair[0], &pair[1]);
            assert!(smaller.length.1 < bigger.length.0);
            assert!(smaller.tail < bigger.tail);
            assert!(smaller.head < bigger.head);
            assert!(smaller.halo < bigger.halo);
            assert!(smaller.stroke.1 < bigger.stroke.1);
            assert!(smaller.brightness < bigger.brightness);
        }
        for size in MeteorSize::ALL {
            assert_eq!(size.profile().size, size);
        }

        // Yellow is warm, white is neutral, blue is cool. Every part of a star
        // uses its own colour.
        let parts = |color: MeteorColor| [color.trail(), color.glow(), color.core()];
        for (r, g, b) in parts(MeteorColor::Yellow) {
            assert!(r > g && g > b && r - b > 40, "yellow {r},{g},{b}");
        }
        for (r, g, b) in parts(MeteorColor::White) {
            let spread = r.max(g).max(b) - r.min(g).min(b);
            assert!(spread <= 32, "white {r},{g},{b}");
        }
        for (r, g, b) in parts(MeteorColor::Blue) {
            assert!(b > g && g > r && b - r > 40, "blue {r},{g},{b}");
        }

        // Every size and colour comes up often, and every pair appears.
        let mut sizes = [0usize; 3];
        let mut colors = [0usize; 3];
        let mut pairs = [[0usize; 3]; 3];
        for cycle in 0..400u64 {
            let meteor = meteor_for_cycle(cycle);
            let profile = meteor.size.profile();
            assert!(profile.length.0 <= meteor.length && meteor.length <= profile.length.1);
            assert!((meteor.dir.length() - 1.0).abs() < 1e-4);
            assert!(meteor.dir.y > 0.0, "a star must fall down the screen");
            sizes[meteor.size.index()] += 1;
            colors[meteor.color.index()] += 1;
            pairs[meteor.size.index()][meteor.color.index()] += 1;
        }
        for count in sizes {
            assert!(count >= 80, "a size came up only {count} times in 400 slots");
        }
        for count in colors {
            assert!(count >= 80, "a colour came up only {count} times in 400 slots");
        }
        for row in pairs {
            for count in row {
                assert!(count > 0, "a size-colour pair never came up");
            }
        }
    }

    #[test]
    fn shooting_stars_are_a_fifth_bigger() {
        // The size table before the 20% growth: path length, head radius, glow
        // radius, and tail widths. Path length, head, glow, and both tail
        // widths must now be 1.2 times these numbers.
        let before = [
            ((120.0, 160.0), 1.3, 3.8, (0.7, 0.8)),
            ((190.0, 250.0), 1.9, 5.3, (1.05, 0.95)),
            ((280.0, 360.0), 2.7, 7.6, (1.5, 1.3)),
        ];
        let close = |a: f32, b: f32| (a - b).abs() < 1e-4;
        for (profile, (length, head, halo, stroke)) in METEOR_PROFILES.iter().zip(before) {
            let size = profile.size;
            assert!(
                close(profile.length.0, length.0 * 1.2) && close(profile.length.1, length.1 * 1.2),
                "{size:?} path {:?} is not 1.2 times {length:?}",
                profile.length
            );
            assert!(close(profile.head, head * 1.2), "{size:?} head");
            assert!(close(profile.halo, halo * 1.2), "{size:?} glow");
            assert!(
                close(profile.stroke.0, stroke.0 * 1.2) && close(profile.stroke.1, stroke.1 * 1.2),
                "{size:?} tail width {:?} is not 1.2 times {stroke:?}",
                profile.stroke
            );
        }
    }

    #[test]
    fn shooting_stars_paint_in_every_size_and_colour() {
        let ctx = eframe::egui::Context::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1120.0, 720.0));
        let scale = sky_scale(rect);
        let paint_at = |time: f32| -> usize {
            let input = eframe::egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                let painter = ctx.layer_painter(eframe::egui::LayerId::background());
                Starfield::paint_shooting_star(&painter, rect, scale, time);
            });
            output.shapes.len()
        };
        let mut seen = [[0usize; 3]; 3];
        for cycle in 0..400u64 {
            let meteor = meteor_for_cycle(cycle);
            let peak = cycle as f32 * METEOR_CYCLE + meteor.delay + METEOR_TRAVEL * 0.5;
            let shapes = paint_at(peak);
            assert_eq!(shapes, 11, "slot {cycle} must draw tail, glow, and core");
            seen[meteor.size.index()][meteor.color.index()] += 1;
        }
        for row in seen {
            for count in row {
                assert!(count > 0, "a size-colour pair never drew");
            }
        }
        // Between two stars nothing is drawn.
        let quiet = (0..400)
            .map(|step| step as f32 * 0.05)
            .find(|&time| active_meteor(time).is_none())
            .expect("a quiet moment");
        assert_eq!(paint_at(quiet), 0);
    }

    #[test]
    fn sky_paint_adds_the_shooting_star_at_its_peak() {
        let ctx = eframe::egui::Context::default();
        let sky = Starfield::new(&ctx);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1120.0, 720.0));
        let shapes_at = |time: f32| -> usize {
            let input = eframe::egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                let painter = ctx.layer_painter(eframe::egui::LayerId::background());
                sky.paint_at(&painter, ctx.screen_rect(), time);
            });
            output.shapes.len()
        };
        // Check one peak for each size: the whole sky must add the 11 parts of
        // the shooting star on top of the stars and the cloud. The slow sway
        // can move a star across the draw edge in 0.6 s; a star draws 1 or 2
        // dots (a white-hot center comes on top for bright stars), and all
        // star glows share one picture, so allow a few shapes either way.
        let mut checked = [false; 3];
        for cycle in 0..400u64 {
            let meteor = meteor_for_cycle(cycle);
            if checked[meteor.size.index()] {
                continue;
            }
            let peak = cycle as f32 * METEOR_CYCLE + meteor.delay + METEOR_TRAVEL * 0.5;
            // 0.6 s later this star has gone and the next slot has not started.
            let after = peak + 0.6;
            assert!(active_meteor(after).is_none());
            let extra = shapes_at(peak) as i64 - shapes_at(after) as i64;
            assert!(
                (8..=14).contains(&extra),
                "slot {cycle}: the sky added {extra} shapes, not 11"
            );
            checked[meteor.size.index()] = true;
            if checked.iter().all(|&done| done) {
                break;
            }
        }
        assert!(checked.iter().all(|&done| done), "not all sizes were checked");
    }
}
