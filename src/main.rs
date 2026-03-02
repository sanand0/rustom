use std::env;
use std::fmt::Write as FmtWrite;
use std::io::{self, Write};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const GLYPHS: &[u8] = b" .'`^,:;Il!i~+_-?][}{1)(|\\/*tfjrxnuvczXYUJCLQ0OZmwqpdbkhao*#MW&8%B@$";

#[derive(Debug, Clone, Copy)]
enum RenderMode {
    Aurora,
    Nebula,
    Hyperdrive,
}

impl RenderMode {
    fn parse(s: &str) -> Option<Self> {
        match s {
            "aurora" => Some(Self::Aurora),
            "nebula" => Some(Self::Nebula),
            "hyperdrive" => Some(Self::Hyperdrive),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Aurora => "aurora",
            Self::Nebula => "nebula",
            Self::Hyperdrive => "hyperdrive",
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum PaletteStyle {
    Aurora,
    Inferno,
    Glacier,
}

impl PaletteStyle {
    fn parse(s: &str) -> Option<Self> {
        match s {
            "aurora" => Some(Self::Aurora),
            "inferno" => Some(Self::Inferno),
            "glacier" => Some(Self::Glacier),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Aurora => "aurora",
            Self::Inferno => "inferno",
            Self::Glacier => "glacier",
        }
    }
}

#[derive(Debug, Clone)]
struct Config {
    seed: u64,
    width: usize,
    height: usize,
    fps: u32,
    seconds: f32,
    orbiters: usize,
    mode: RenderMode,
    palette: PaletteStyle,
}

impl Config {
    fn parse() -> Result<Self, String> {
        let mut seed = seed_from_time();
        let mut width = env_usize("COLUMNS").unwrap_or(108);
        let mut height = env_usize("LINES").unwrap_or(34);
        let mut fps = 30;
        let mut seconds: f32 = 16.0;
        let mut orbiters = 5;
        let mut mode = RenderMode::Aurora;
        let mut palette = PaletteStyle::Aurora;

        if height > 3 {
            height -= 2;
        }

        let args: Vec<String> = env::args().skip(1).collect();
        let mut i = 0;
        while i < args.len() {
            match args[i].as_str() {
                "--seed" => {
                    seed = parse_value(&args, &mut i, "--seed")?;
                }
                "--width" => {
                    width = parse_value(&args, &mut i, "--width")?;
                }
                "--height" => {
                    height = parse_value(&args, &mut i, "--height")?;
                }
                "--fps" => {
                    fps = parse_value(&args, &mut i, "--fps")?;
                }
                "--seconds" => {
                    seconds = parse_value(&args, &mut i, "--seconds")?;
                }
                "--orbiters" => {
                    orbiters = parse_value(&args, &mut i, "--orbiters")?;
                }
                "--mode" => {
                    let raw = next_arg(&args, &mut i, "--mode")?;
                    mode = RenderMode::parse(&raw).ok_or_else(|| {
                        format!(
                            "Invalid mode: {raw}\nSupported: aurora | nebula | hyperdrive\n\n{}",
                            usage()
                        )
                    })?;
                }
                "--palette" => {
                    let raw = next_arg(&args, &mut i, "--palette")?;
                    palette = PaletteStyle::parse(&raw).ok_or_else(|| {
                        format!(
                            "Invalid palette: {raw}\nSupported: aurora | inferno | glacier\n\n{}",
                            usage()
                        )
                    })?;
                }
                "--help" | "-h" => {
                    return Err(usage().to_string());
                }
                unknown => {
                    return Err(format!("Unknown flag: {unknown}\n\n{}", usage()));
                }
            }
            i += 1;
        }

        width = width.clamp(40, 280);
        height = height.clamp(20, 120);
        fps = fps.clamp(1, 120);
        seconds = seconds.clamp(1.0, 600.0);
        orbiters = orbiters.clamp(1, 18);

        Ok(Self {
            seed,
            width,
            height,
            fps,
            seconds,
            orbiters,
            mode,
            palette,
        })
    }
}

fn parse_value<T: std::str::FromStr>(
    args: &[String],
    i: &mut usize,
    flag: &str,
) -> Result<T, String> {
    let Some(value) = args.get(*i + 1) else {
        return Err(format!("Missing value for {flag}\n\n{}", usage()));
    };
    *i += 1;
    value
        .parse::<T>()
        .map_err(|_| format!("Invalid value for {flag}: {value}\n\n{}", usage()))
}

fn next_arg(args: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    let Some(value) = args.get(*i + 1) else {
        return Err(format!("Missing value for {flag}\n\n{}", usage()));
    };
    *i += 1;
    Ok(value.clone())
}

fn usage() -> &'static str {
    "Rust Aurora: a real-time, seeded cosmic automaton in your terminal\n\
     Usage:\n\
       cargo run --release -- [--seed N] [--width N] [--height N] [--fps N] [--seconds N] [--orbiters N] [--mode NAME] [--palette NAME]\n\
     Example:\n\
       cargo run --release -- --seed 42 --seconds 25 --fps 40 --orbiters 7 --mode hyperdrive --palette inferno"
}

#[derive(Clone)]
struct Rng64 {
    state: u64,
}

impl Rng64 {
    fn new(seed: u64) -> Self {
        let state = if seed == 0 { 0x9E3779B97F4A7C15 } else { seed };
        Self { state }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as u32) as f32 / ((1u32 << 24) as f32)
    }

    fn range_f32(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.next_f32()
    }
}

#[derive(Clone, Debug)]
struct Orbiter {
    cx: f32,
    cy: f32,
    ax: f32,
    ay: f32,
    omega: f32,
    phase: f32,
    strength: f32,
}

impl Orbiter {
    fn position(&self, t: f32) -> (f32, f32) {
        let wt = self.omega * t + self.phase;
        (
            self.cx + self.ax * wt.sin(),
            self.cy + self.ay * (wt * 1.113).cos(),
        )
    }
}

struct Simulation {
    width: usize,
    height: usize,
    seed: u64,
    energy: Vec<f32>,
    scratch: Vec<f32>,
    stars: Vec<f32>,
    orbiters: Vec<Orbiter>,
}

impl Simulation {
    fn new(cfg: &Config) -> Self {
        let size = cfg.width * cfg.height;
        let mut rng = Rng64::new(cfg.seed ^ 0xA5A5_5A5A_D3C1_BA7E);

        let mut orbiters = Vec::with_capacity(cfg.orbiters);
        for _ in 0..cfg.orbiters {
            orbiters.push(Orbiter {
                cx: rng.range_f32(0.18, 0.82) * cfg.width as f32,
                cy: rng.range_f32(0.16, 0.84) * cfg.height as f32,
                ax: rng.range_f32(6.0, 26.0),
                ay: rng.range_f32(4.0, 20.0),
                omega: rng.range_f32(0.3, 1.7),
                phase: rng.range_f32(0.0, std::f32::consts::TAU),
                strength: rng.range_f32(0.18, 0.52),
            });
        }

        let mut stars = vec![0.0; size];
        for y in 0..cfg.height {
            for x in 0..cfg.width {
                let idx = y * cfg.width + x;
                let n = fbm(
                    x as f32 * 0.19,
                    y as f32 * 0.19,
                    0.0,
                    cfg.seed ^ 0xC0FFEE12_34AA_55EE,
                );
                let sparkle = if n > 0.78 {
                    ((n - 0.78) * 4.8).powf(2.0)
                } else {
                    0.0
                };
                stars[idx] = sparkle.min(1.0);
            }
        }

        let mut energy = vec![0.0; size];
        for y in 0..cfg.height {
            for x in 0..cfg.width {
                let idx = y * cfg.width + x;
                let base = fbm(
                    x as f32 * 0.06,
                    y as f32 * 0.08,
                    0.0,
                    cfg.seed ^ 0x11D0_48DA_329B_99AB,
                );
                energy[idx] = (base * base * 0.55).clamp(0.0, 1.0);
            }
        }

        Self {
            width: cfg.width,
            height: cfg.height,
            seed: cfg.seed,
            energy,
            scratch: vec![0.0; size],
            stars,
            orbiters,
        }
    }

    fn update(&mut self, t: f32, dt: f32, mode: RenderMode) {
        let (diffusion, force_gain, flow_gain, damping, ambient_kick, turbulence_gain) = match mode
        {
            RenderMode::Aurora => (2.4, 0.92, 0.82, 0.78, 0.03, 0.22),
            RenderMode::Nebula => (1.85, 1.1, 0.66, 0.48, 0.07, 0.16),
            RenderMode::Hyperdrive => (3.3, 1.45, 1.28, 1.08, 0.01, 0.34),
        };

        for y in 0..self.height {
            for x in 0..self.width {
                let idx = y * self.width + x;

                let c = self.energy[idx];
                let l = self.energy[y * self.width + ((x + self.width - 1) % self.width)];
                let r = self.energy[y * self.width + ((x + 1) % self.width)];
                let u = self.energy[((y + self.height - 1) % self.height) * self.width + x];
                let d = self.energy[((y + 1) % self.height) * self.width + x];
                let lap = l + r + u + d - 4.0 * c;

                let mut field_force = 0.0;
                for orb in &self.orbiters {
                    let (ox, oy) = orb.position(t);
                    let dx = x as f32 - ox;
                    let dy = y as f32 - oy;
                    let dist2 = dx * dx + dy * dy + 1.8;
                    field_force += orb.strength / dist2;
                }

                let flow = fbm(
                    x as f32 * 0.041 + t * 0.55,
                    y as f32 * 0.043 - t * 0.37,
                    t * 0.2,
                    self.seed ^ 0xBBBB_AAAA_1111_7777,
                ) * 2.0
                    - 1.0;

                let turbulence = (flow * 1.8 + field_force * 12.0 + t * (0.6 + turbulence_gain))
                    .sin()
                    * turbulence_gain;

                let next = c + dt
                    * (diffusion * lap + force_gain * field_force + flow_gain * flow + turbulence
                        - damping * c
                        + ambient_kick);
                self.scratch[idx] = next.clamp(0.0, 1.35);
            }
        }

        std::mem::swap(&mut self.energy, &mut self.scratch);
    }

    fn render(&self, t: f32, frame: usize, cfg: &Config, out: &mut String) {
        out.push_str("\x1b[H");

        let mut last_color = (0u8, 0u8, 0u8);
        let mut color_set = false;
        let center_x = self.width as f32 * 0.5;
        let center_y = self.height as f32 * 0.5;
        let inv_radius = 1.0 / center_x.min(center_y).max(1.0);

        for y in 0..self.height {
            let y_norm = y as f32 / self.height.max(1) as f32;
            for x in 0..self.width {
                let idx = y * self.width + x;

                let twinkle_phase = t * 6.7 + idx as f32 * 0.017;
                let twinkle = self.stars[idx] * (0.2 + 0.8 * (twinkle_phase.sin() * 0.5 + 0.5));

                let mut val = (self.energy[idx] + twinkle * 1.4).clamp(0.0, 1.0);
                match cfg.mode {
                    RenderMode::Aurora => {}
                    RenderMode::Nebula => {
                        let cloud =
                            (t * 0.45 + x as f32 * 0.015 - y as f32 * 0.012).sin() * 0.5 + 0.5;
                        val = (0.76 * val + 0.24 * cloud).clamp(0.0, 1.0);
                    }
                    RenderMode::Hyperdrive => {
                        let dx = (x as f32 - center_x) * inv_radius;
                        let dy = (y as f32 - center_y) * inv_radius;
                        let radial = (dx * dx + dy * dy).sqrt();
                        let streak = ((1.0 - radial).max(0.0)
                            * (t * 18.0 + radial * 95.0 + dx * 9.0 - dy * 7.0).sin().abs())
                        .powf(0.55);
                        val = (0.55 * val + 0.75 * streak).clamp(0.0, 1.0);
                    }
                }
                let glyph_idx = ((GLYPHS.len() - 1) as f32 * val.powf(1.1)) as usize;
                let glyph = GLYPHS[glyph_idx.min(GLYPHS.len() - 1)] as char;

                let horizon_bias = (1.0 - (y_norm - 0.45).abs() * 1.65).clamp(0.0, 1.0);
                let hue_wave = 0.5 + 0.5 * (t * 0.8 + x as f32 * 0.03 + y as f32 * 0.02).sin();
                let palette_t =
                    (0.66 * val + 0.24 * horizon_bias + 0.10 * hue_wave).clamp(0.0, 1.0);
                let (r, g, b) = palette(palette_t, cfg.palette);

                if !color_set || (r, g, b) != last_color {
                    let _ = write!(out, "\x1b[38;2;{};{};{}m", r, g, b);
                    last_color = (r, g, b);
                    color_set = true;
                }

                out.push(glyph);
            }
            out.push('\n');
        }

        out.push_str("\x1b[0m");
        let _ = write!(
            out,
            "Rust Aurora | frame {:>4} | seed {} | {}x{} @ {}fps | orbiters {} | mode {} | palette {}\n",
            frame,
            cfg.seed,
            cfg.width,
            cfg.height,
            cfg.fps,
            cfg.orbiters,
            cfg.mode.as_str(),
            cfg.palette.as_str()
        );
        out.push_str("Press Ctrl+C to stop. Replay with a custom --seed for a different universe.");
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    (
        lerp(a.0 as f32, b.0 as f32, t).round() as u8,
        lerp(a.1 as f32, b.1 as f32, t).round() as u8,
        lerp(a.2 as f32, b.2 as f32, t).round() as u8,
    )
}

fn palette(t: f32, style: PaletteStyle) -> (u8, u8, u8) {
    let t = t.clamp(0.0, 1.0);
    let stops = match style {
        PaletteStyle::Aurora => [
            (5, 10, 28),
            (35, 22, 92),
            (26, 117, 165),
            (58, 208, 173),
            (251, 242, 163),
        ],
        PaletteStyle::Inferno => [
            (15, 7, 6),
            (88, 14, 8),
            (169, 43, 15),
            (241, 118, 28),
            (255, 232, 162),
        ],
        PaletteStyle::Glacier => [
            (2, 14, 25),
            (9, 52, 86),
            (31, 104, 143),
            (122, 207, 232),
            (233, 251, 255),
        ],
    };

    let scaled = t * 4.0;
    let idx = scaled.floor().clamp(0.0, 3.0) as usize;
    let local_t = scaled - idx as f32;
    lerp_rgb(stops[idx], stops[idx + 1], local_t)
}

fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn hash_u64(mut x: u64) -> u64 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    x ^ (x >> 33)
}

fn random01(x: i32, y: i32, seed: u64) -> f32 {
    let packed = ((x as u64) << 32) ^ (y as u32 as u64) ^ seed;
    let h = hash_u64(packed);
    ((h >> 40) as u32) as f32 / ((1u32 << 24) as f32)
}

fn value_noise(x: f32, y: f32, seed: u64) -> f32 {
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let tx = x - x.floor();
    let ty = y - y.floor();

    let n00 = random01(x0, y0, seed);
    let n10 = random01(x0 + 1, y0, seed);
    let n01 = random01(x0, y0 + 1, seed);
    let n11 = random01(x0 + 1, y0 + 1, seed);

    let sx = smoothstep(tx);
    let sy = smoothstep(ty);

    let ix0 = lerp(n00, n10, sx);
    let ix1 = lerp(n01, n11, sx);
    lerp(ix0, ix1, sy)
}

fn fbm(x: f32, y: f32, t: f32, seed: u64) -> f32 {
    let mut freq = 1.0;
    let mut amp = 0.55;
    let mut sum = 0.0;
    let mut norm = 0.0;

    for octave in 0..5u64 {
        let drift_x = t * 0.23 * (octave as f32 + 1.0);
        let drift_y = -t * 0.17 * (octave as f32 + 1.0);
        let n = value_noise(
            x * freq + drift_x,
            y * freq + drift_y,
            seed.wrapping_add(octave.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
        );
        sum += n * amp;
        norm += amp;
        freq *= 2.03;
        amp *= 0.54;
    }

    if norm > 0.0 { sum / norm } else { 0.0 }
}

fn seed_from_time() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    hash_u64(nanos ^ 0xDEC0_DED0_BAAD_F00D)
}

fn env_usize(name: &str) -> Option<usize> {
    env::var(name).ok()?.parse::<usize>().ok()
}

struct TerminalGuard;

impl TerminalGuard {
    fn activate() -> io::Result<Self> {
        let mut stdout = io::stdout();
        stdout.write_all(b"\x1b[?1049h\x1b[2J\x1b[H\x1b[?25l")?;
        stdout.flush()?;
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let mut stdout = io::stdout();
        let _ = stdout.write_all(b"\x1b[0m\x1b[?25h\x1b[?1049l");
        let _ = stdout.flush();
    }
}

fn run(cfg: &Config) -> io::Result<()> {
    let _guard = TerminalGuard::activate()?;
    let mut sim = Simulation::new(cfg);

    let frame_duration = Duration::from_secs_f32(1.0 / cfg.fps as f32);
    let total_frames = (cfg.seconds * cfg.fps as f32).round() as usize;

    let mut stdout = io::stdout();
    let start = Instant::now();

    for frame in 0..total_frames {
        let frame_start = Instant::now();
        let t = start.elapsed().as_secs_f32();

        sim.update(t, 1.0 / cfg.fps as f32, cfg.mode);

        let mut buffer = String::with_capacity((cfg.width + 40) * (cfg.height + 3));
        sim.render(t, frame, cfg, &mut buffer);
        stdout.write_all(buffer.as_bytes())?;
        stdout.flush()?;

        let elapsed = frame_start.elapsed();
        if elapsed < frame_duration {
            thread::sleep(frame_duration - elapsed);
        }
    }

    Ok(())
}

fn main() {
    if env::args().any(|arg| arg == "--help" || arg == "-h") {
        println!("{}", usage());
        return;
    }

    let cfg = match Config::parse() {
        Ok(cfg) => cfg,
        Err(msg) => {
            eprintln!("{msg}");
            std::process::exit(2);
        }
    };

    if let Err(err) = run(&cfg) {
        eprintln!("runtime error: {err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_has_expected_endpoints() {
        assert_eq!(palette(0.0, PaletteStyle::Aurora), (5, 10, 28));
        assert_eq!(palette(1.0, PaletteStyle::Aurora), (251, 242, 163));
        assert_eq!(palette(0.0, PaletteStyle::Inferno), (15, 7, 6));
        assert_eq!(palette(1.0, PaletteStyle::Glacier), (233, 251, 255));
        assert_ne!(
            palette(0.2, PaletteStyle::Aurora),
            palette(0.8, PaletteStyle::Aurora)
        );
    }

    #[test]
    fn fbm_is_normalized() {
        for y in 0..20 {
            for x in 0..20 {
                let n = fbm(x as f32 * 0.3, y as f32 * 0.25, 0.7, 1234);
                assert!((0.0..=1.0).contains(&n));
            }
        }

        let a = fbm(1.3, 2.7, 0.9, 9876);
        let b = fbm(1.3, 2.7, 0.9, 9876);
        assert!((a - b).abs() < 1e-6);
    }
}
