use std::env;
use std::f32::consts::PI;
use std::fmt::Write as FmtWrite;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::time::{SystemTime, UNIX_EPOCH};

const STEPS_PER_BAR: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Style {
    Neon,
    Ambient,
    Fractal,
}

impl Style {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "neon" => Some(Self::Neon),
            "ambient" => Some(Self::Ambient),
            "fractal" => Some(Self::Fractal),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Neon => "neon",
            Self::Ambient => "ambient",
            Self::Fractal => "fractal",
        }
    }
}

#[derive(Debug, Clone)]
struct Config {
    seconds: f32,
    sample_rate: u32,
    bpm: f32,
    swing: f32,
    seed: u64,
    style: Style,
    output: String,
    arrangement_out: Option<String>,
}

impl Config {
    fn parse() -> Result<Self, String> {
        let mut seconds = 48.0f32;
        let mut sample_rate = 44_100u32;
        let mut bpm = 118.0f32;
        let mut swing = 0.08f32;
        let mut seed = seed_from_time();
        let mut style = Style::Neon;
        let mut output = String::from("sonicloom.wav");
        let mut arrangement_out: Option<String> = None;

        let args: Vec<String> = env::args().skip(1).collect();
        let mut i = 0usize;
        while i < args.len() {
            match args[i].as_str() {
                "--seconds" => seconds = parse_value(&args, &mut i, "--seconds")?,
                "--sample-rate" => sample_rate = parse_value(&args, &mut i, "--sample-rate")?,
                "--bpm" => bpm = parse_value(&args, &mut i, "--bpm")?,
                "--swing" => swing = parse_value(&args, &mut i, "--swing")?,
                "--seed" => seed = parse_value(&args, &mut i, "--seed")?,
                "--output" => output = next_arg(&args, &mut i, "--output")?,
                "--arrangement-out" => {
                    arrangement_out = Some(next_arg(&args, &mut i, "--arrangement-out")?)
                }
                "--style" => {
                    let raw = next_arg(&args, &mut i, "--style")?;
                    style = Style::parse(&raw).ok_or_else(|| {
                        format!(
                            "Invalid style: {raw}\nSupported: neon | ambient | fractal\n\n{}",
                            usage()
                        )
                    })?;
                }
                "--help" | "-h" => return Err(usage().to_string()),
                flag => return Err(format!("Unknown flag: {flag}\n\n{}", usage())),
            }
            i += 1;
        }

        Ok(Self {
            seconds: seconds.clamp(4.0, 420.0),
            sample_rate: sample_rate.clamp(8_000, 96_000),
            bpm: bpm.clamp(55.0, 220.0),
            swing: swing.clamp(0.0, 0.45),
            seed,
            style,
            output,
            arrangement_out,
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
    "SonicLoom: a procedural song composer + synthesizer in pure Rust\n\
     Usage:\n\
       cargo run --release --bin sonicloom -- [--style NAME] [--seconds N] [--bpm N] [--swing N] [--sample-rate N] [--seed N] [--output FILE] [--arrangement-out FILE]\n\
     Styles:\n\
       neon | ambient | fractal\n\
     Example:\n\
       cargo run --release --bin sonicloom -- --style fractal --seconds 75 --bpm 132 --swing 0.14 --seed 42 --output fractal.wav --arrangement-out fractal.json"
}

#[derive(Clone)]
struct Rng64 {
    state: u64,
}

impl Rng64 {
    fn new(seed: u64) -> Self {
        let state = if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        };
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

    fn signed(&mut self) -> f32 {
        self.next_f32() * 2.0 - 1.0
    }

    fn range_i32(&mut self, min: i32, max_inclusive: i32) -> i32 {
        min + (self.next_u64() % (max_inclusive - min + 1) as u64) as i32
    }

    fn chance(&mut self, probability: f32) -> bool {
        self.next_f32() < probability
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Intro,
    Build,
    Drop,
    Break,
    Finale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Instrument {
    Kick,
    Snare,
    Hat,
    Bass,
    Pad,
    Lead,
}

#[derive(Clone, Debug)]
struct NoteEvent {
    start_sample: usize,
    end_sample: usize,
    freq_hz: f32,
    velocity: f32,
    pan: f32,
    instrument: Instrument,
}

#[derive(Clone)]
struct Song {
    events: Vec<NoteEvent>,
    kick_triggers: Vec<usize>,
    total_samples: usize,
}

fn midi_to_freq(note: i32) -> f32 {
    440.0 * (2.0f32).powf((note as f32 - 69.0) / 12.0)
}

fn section_for_bar(bar: usize, total_bars: usize) -> Section {
    if total_bars == 0 {
        return Section::Intro;
    }

    let p = bar as f32 / total_bars as f32;
    if p < 0.18 {
        Section::Intro
    } else if p < 0.35 {
        Section::Build
    } else if p < 0.68 {
        Section::Drop
    } else if p < 0.82 {
        Section::Break
    } else {
        Section::Finale
    }
}

fn section_energy(section: Section) -> f32 {
    match section {
        Section::Intro => 0.35,
        Section::Build => 0.66,
        Section::Drop => 1.0,
        Section::Break => 0.5,
        Section::Finale => 0.88,
    }
}

fn step_to_sample(step: usize, step_samples: f32, swing: f32) -> usize {
    let mut position = step as f32 * step_samples;
    if step % 2 == 1 {
        position += step_samples * swing * 0.5;
    }
    position.max(0.0).round() as usize
}

fn add_note_steps(
    events: &mut Vec<NoteEvent>,
    kick_triggers: &mut Vec<usize>,
    total_samples: usize,
    step_samples: f32,
    swing: f32,
    start_step: usize,
    length_steps: f32,
    midi: i32,
    velocity: f32,
    pan: f32,
    instrument: Instrument,
) {
    let start_sample = step_to_sample(start_step, step_samples, swing).min(total_samples);
    let end_step = start_step as f32 + length_steps;
    let end_sample = step_to_sample(end_step.round() as usize, step_samples, swing)
        .min(total_samples)
        .max(start_sample + 1);

    if start_sample >= total_samples {
        return;
    }

    events.push(NoteEvent {
        start_sample,
        end_sample,
        freq_hz: midi_to_freq(midi),
        velocity: velocity.clamp(0.0, 2.0),
        pan: pan.clamp(-1.0, 1.0),
        instrument,
    });

    if instrument == Instrument::Kick {
        kick_triggers.push(start_sample);
    }
}

fn build_song(cfg: &Config) -> Song {
    let step_duration = 60.0 / cfg.bpm / 4.0;
    let step_samples = step_duration * cfg.sample_rate as f32;
    let total_steps = (cfg.seconds / step_duration).ceil() as usize;
    let total_bars = (total_steps / STEPS_PER_BAR).max(1);
    let total_samples = (cfg.seconds * cfg.sample_rate as f32).round() as usize;

    let key = match cfg.style {
        Style::Neon => 57,
        Style::Ambient => 50,
        Style::Fractal => 53,
    };

    let progression: &[i32] = match cfg.style {
        Style::Neon => &[0, 5, 3, 7],
        Style::Ambient => &[0, 2, 5, 3, 7, 5],
        Style::Fractal => &[0, 7, 10, 3, 8, 5, 2, 11],
    };

    let lead_scale: &[i32] = match cfg.style {
        Style::Neon => &[0, 3, 5, 7, 10, 12],
        Style::Ambient => &[0, 2, 3, 5, 7, 9, 10, 12],
        Style::Fractal => &[0, 1, 4, 5, 7, 8, 10, 12],
    };

    let mut rng = Rng64::new(cfg.seed ^ 0xA11C_E555_7744_2201);
    let mut events = Vec::new();
    let mut kick_triggers = Vec::new();

    for bar in 0..=total_bars {
        let section = section_for_bar(bar, total_bars);
        let energy = section_energy(section);
        let root = key + progression[bar % progression.len()];
        let chord = match cfg.style {
            Style::Neon => [0, 3, 7, 10],
            Style::Ambient => [0, 5, 7, 10],
            Style::Fractal => [0, 4, 7, 11],
        };

        let bar_start = bar * STEPS_PER_BAR;

        let kick_pattern: [u8; STEPS_PER_BAR] = match cfg.style {
            Style::Neon => [1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 1, 0, 1, 0, 0, 0],
            Style::Ambient => [1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0],
            Style::Fractal => [1, 0, 1, 0, 0, 1, 0, 0, 1, 0, 1, 0, 1, 0, 0, 1],
        };

        for step in 0..STEPS_PER_BAR {
            let absolute = bar_start + step;
            if kick_pattern[step] == 1
                && section != Section::Break
                && (section != Section::Intro || step == 0 || rng.chance(0.15))
            {
                add_note_steps(
                    &mut events,
                    &mut kick_triggers,
                    total_samples,
                    step_samples,
                    cfg.swing,
                    absolute,
                    1.8,
                    36,
                    0.95 * energy,
                    0.0,
                    Instrument::Kick,
                );
            }

            if (step == 4 || step == 12) && section != Section::Intro {
                add_note_steps(
                    &mut events,
                    &mut kick_triggers,
                    total_samples,
                    step_samples,
                    cfg.swing,
                    absolute,
                    1.0,
                    39,
                    0.75 * energy,
                    0.0,
                    Instrument::Snare,
                );
            }

            let hat_density = match section {
                Section::Intro => 0.22,
                Section::Build => 0.55,
                Section::Drop => 0.82,
                Section::Break => 0.3,
                Section::Finale => 0.72,
            };
            if step % 2 == 1 && rng.chance(hat_density) {
                add_note_steps(
                    &mut events,
                    &mut kick_triggers,
                    total_samples,
                    step_samples,
                    cfg.swing,
                    absolute,
                    0.45,
                    92,
                    0.35 + 0.35 * rng.next_f32(),
                    rng.signed() * 0.16,
                    Instrument::Hat,
                );
            }
        }

        if section != Section::Break {
            for beat in 0..4 {
                let start = bar_start + beat * 4;
                let jump = if cfg.style == Style::Fractal && beat % 2 == 1 {
                    7
                } else if cfg.style == Style::Ambient && beat == 2 {
                    5
                } else {
                    0
                };
                let bass_note = root - 12 + jump;
                let len = if cfg.style == Style::Ambient {
                    3.6
                } else {
                    2.9
                };
                add_note_steps(
                    &mut events,
                    &mut kick_triggers,
                    total_samples,
                    step_samples,
                    cfg.swing,
                    start,
                    len,
                    bass_note,
                    0.7 * energy,
                    -0.12,
                    Instrument::Bass,
                );
            }
        }

        let pad_gain = match section {
            Section::Intro => 0.6,
            Section::Build => 0.75,
            Section::Drop => 0.55,
            Section::Break => 0.95,
            Section::Finale => 0.72,
        };
        for (idx, interval) in chord.iter().enumerate() {
            let pan = -0.45 + idx as f32 * 0.3;
            add_note_steps(
                &mut events,
                &mut kick_triggers,
                total_samples,
                step_samples,
                cfg.swing,
                bar_start,
                15.4,
                root + interval + 12,
                pad_gain * (0.48 + rng.next_f32() * 0.18),
                pan,
                Instrument::Pad,
            );
        }

        if section != Section::Intro {
            let mut motif = rng.range_i32(0, lead_scale.len() as i32 - 1) as usize;
            let spacing = match cfg.style {
                Style::Ambient => 4,
                Style::Neon => 2,
                Style::Fractal => 1,
            };

            for step in (0..STEPS_PER_BAR).step_by(spacing) {
                if section == Section::Break && step % 4 != 0 {
                    continue;
                }

                if cfg.style == Style::Ambient && rng.chance(0.38) {
                    continue;
                }

                motif = (motif + rng.range_i32(0, 2) as usize) % lead_scale.len();
                let octave = if cfg.style == Style::Fractal { 24 } else { 12 };
                let note = root + lead_scale[motif] + octave;
                let velocity = (0.35 + rng.next_f32() * 0.5) * energy;
                let pan = (step as f32 / STEPS_PER_BAR as f32 * 2.0 - 1.0) * 0.7;
                add_note_steps(
                    &mut events,
                    &mut kick_triggers,
                    total_samples,
                    step_samples,
                    cfg.swing,
                    bar_start + step,
                    if spacing == 1 { 0.8 } else { 1.5 },
                    note,
                    velocity,
                    pan,
                    Instrument::Lead,
                );
            }
        }
    }

    Song {
        events,
        kick_triggers,
        total_samples,
    }
}

fn adsr(t: f32, dur: f32, attack: f32, decay: f32, sustain: f32, release: f32) -> f32 {
    let attack = attack.max(1e-5);
    let decay = decay.max(1e-5);
    let release = release.max(1e-5);

    let sustain_start = attack + decay;
    let release_start = (dur - release).max(sustain_start);

    if t < 0.0 || t >= dur {
        0.0
    } else if t < attack {
        t / attack
    } else if t < sustain_start {
        let x = (t - attack) / decay;
        1.0 + (sustain - 1.0) * x
    } else if t < release_start {
        sustain
    } else {
        let x = (t - release_start) / release;
        sustain * (1.0 - x).clamp(0.0, 1.0)
    }
}

fn saw(phase: f32) -> f32 {
    let v = phase / (2.0 * PI);
    2.0 * (v - (v + 0.5).floor())
}

fn square(phase: f32) -> f32 {
    if phase.sin() >= 0.0 { 1.0 } else { -1.0 }
}

fn soft_clip(x: f32) -> f32 {
    x.tanh()
}

fn pan_gains(pan: f32) -> (f32, f32) {
    let angle = (pan.clamp(-1.0, 1.0) + 1.0) * PI * 0.25;
    (angle.cos(), angle.sin())
}

fn render_event(event: &NoteEvent, sr: f32, seed: u64, left: &mut [f32], right: &mut [f32]) {
    let start = event.start_sample.min(left.len());
    let end = event.end_sample.min(left.len());
    if end <= start {
        return;
    }

    let dur_samples = end - start;
    let dur = dur_samples as f32 / sr;
    let (gain_l, gain_r) = pan_gains(event.pan);

    let mut phase = 0.0f32;
    let mut phase_b = 0.0f32;
    let mut phase_c = 0.0f32;
    let mut lowpass = 0.0f32;
    let mut rng = Rng64::new(seed ^ ((start as u64) << 19) ^ (event.instrument as u8 as u64));

    for i in 0..dur_samples {
        let t = i as f32 / sr;
        let sample = match event.instrument {
            Instrument::Kick => {
                let p = (t / dur.max(1e-5)).clamp(0.0, 1.0);
                let freq = 160.0 * (1.0 - p).powf(2.2) + 42.0;
                phase += 2.0 * PI * freq / sr;
                let body = phase.sin();
                let click = (2.0 * PI * 2100.0 * t).sin() * (-70.0 * t).exp();
                (body * 0.95 + click * 0.16) * (-8.5 * p).exp() * event.velocity * 1.35
            }
            Instrument::Snare => {
                phase += 2.0 * PI * 210.0 / sr;
                let tone = phase.sin() * (-18.0 * t).exp() * 0.38;
                let noise = rng.signed() * (-28.0 * t).exp() * 0.86;
                (tone + noise) * event.velocity * 0.78
            }
            Instrument::Hat => {
                phase += 2.0 * PI * 8200.0 / sr;
                phase_b += 2.0 * PI * 11300.0 / sr;
                let metallic = (phase.sin() * 0.7 + phase_b.sin() * 0.3) * (-95.0 * t).exp();
                let noise = rng.signed() * (-140.0 * t).exp();
                (metallic * 0.35 + noise * 0.8) * event.velocity * 0.45
            }
            Instrument::Bass => {
                phase += 2.0 * PI * event.freq_hz / sr;
                phase_b += 2.0 * PI * event.freq_hz * 0.5 / sr;
                let env = adsr(t, dur, 0.004, 0.08, 0.72, 0.08);
                let raw = 0.68 * saw(phase) + 0.32 * phase_b.sin();
                let cutoff = (event.freq_hz / 1800.0).clamp(0.01, 0.22);
                lowpass += cutoff * (raw - lowpass);
                lowpass * env * event.velocity * 0.85
            }
            Instrument::Pad => {
                let detune = 0.004;
                phase += 2.0 * PI * event.freq_hz * (1.0 - detune) / sr;
                phase_b += 2.0 * PI * event.freq_hz * (1.0 + detune) / sr;
                phase_c += 2.0 * PI * event.freq_hz * 2.0 / sr;
                let env = adsr(t, dur, 0.12, 0.35, 0.74, 0.45);
                let shimmer = (2.0 * PI * 0.12 * t).sin() * 0.15 + 1.0;
                let raw = (saw(phase) + saw(phase_b)) * 0.38 + phase_c.sin() * 0.24;
                let cutoff = 0.03;
                lowpass += cutoff * (raw - lowpass);
                lowpass * env * shimmer * event.velocity * 0.48
            }
            Instrument::Lead => {
                let vibrato = 1.0 + 0.004 * (2.0 * PI * 5.5 * t).sin();
                phase += 2.0 * PI * event.freq_hz * vibrato / sr;
                phase_b += 2.0 * PI * event.freq_hz * 2.0 / sr;
                let env = adsr(t, dur, 0.007, 0.08, 0.42, 0.09);
                let raw = square(phase) * 0.56 + phase.sin() * 0.32 + phase_b.sin() * 0.12;
                raw * env * event.velocity * 0.46
            }
        };

        let idx = start + i;
        left[idx] += sample * gain_l;
        right[idx] += sample * gain_r;
    }
}

fn apply_sidechain(
    music_l: &mut [f32],
    music_r: &mut [f32],
    kick_triggers: &[usize],
    sample_rate: u32,
    style: Style,
) {
    let (depth, release_sec) = match style {
        Style::Neon => (0.38, 0.26),
        Style::Ambient => (0.18, 0.38),
        Style::Fractal => (0.44, 0.22),
    };

    let release_samples = (release_sec * sample_rate as f32) as usize;
    let mut pump = vec![0.0f32; music_l.len()];

    for &start in kick_triggers {
        for i in 0..release_samples {
            let idx = start + i;
            if idx >= pump.len() {
                break;
            }
            let x = i as f32 / release_samples.max(1) as f32;
            let env = (1.0 - x).powf(2.0);
            if env > pump[idx] {
                pump[idx] = env;
            }
        }
    }

    for i in 0..music_l.len() {
        let g = 1.0 - depth * pump[i];
        music_l[i] *= g;
        music_r[i] *= g;
    }
}

fn apply_ping_pong_delay(left: &mut [f32], right: &mut [f32], cfg: &Config) {
    let (beats, feedback, wet) = match cfg.style {
        Style::Neon => (0.75, 0.48, 0.23),
        Style::Ambient => (1.25, 0.62, 0.29),
        Style::Fractal => (0.5, 0.42, 0.21),
    };

    let delay_samples = ((60.0 / cfg.bpm) * beats * cfg.sample_rate as f32) as usize;
    let delay_samples = delay_samples.max(1);

    let mut delay_l = vec![0.0f32; delay_samples];
    let mut delay_r = vec![0.0f32; delay_samples];

    for i in 0..left.len() {
        let idx = i % delay_samples;
        let dl = delay_l[idx];
        let dr = delay_r[idx];

        let dry_l = left[i];
        let dry_r = right[i];

        left[i] = dry_l + dr * wet;
        right[i] = dry_r + dl * wet;

        delay_l[idx] = dry_l + dr * feedback;
        delay_r[idx] = dry_r + dl * feedback;
    }
}

fn apply_reverb(left: &mut [f32], right: &mut [f32], sample_rate: u32, style: Style) {
    let taps = match style {
        Style::Neon => [0.013, 0.021, 0.034, 0.055],
        Style::Ambient => [0.017, 0.031, 0.051, 0.081],
        Style::Fractal => [0.011, 0.019, 0.029, 0.047],
    };

    let gains = match style {
        Style::Neon => [0.42, 0.28, 0.22, 0.16],
        Style::Ambient => [0.49, 0.36, 0.27, 0.20],
        Style::Fractal => [0.38, 0.25, 0.18, 0.14],
    };

    let tap_samples = [
        (taps[0] * sample_rate as f32) as usize,
        (taps[1] * sample_rate as f32) as usize,
        (taps[2] * sample_rate as f32) as usize,
        (taps[3] * sample_rate as f32) as usize,
    ];

    let start = tap_samples.into_iter().max().unwrap_or(1);

    for i in start..left.len() {
        let mut acc_l = 0.0f32;
        let mut acc_r = 0.0f32;

        for (tap, gain) in tap_samples.iter().zip(gains) {
            acc_l += left[i - *tap] * gain;
            acc_r += right[i - *tap] * gain;
        }

        left[i] += acc_l * 0.16 + acc_r * 0.06;
        right[i] += acc_r * 0.16 + acc_l * 0.06;
    }
}

fn master_bus(left: &mut [f32], right: &mut [f32]) {
    let mut peak = 1e-6f32;
    for i in 0..left.len() {
        peak = peak.max(left[i].abs()).max(right[i].abs());
    }

    let target = 0.95f32;
    let gain = if peak > target { target / peak } else { 1.0 };

    for i in 0..left.len() {
        left[i] = soft_clip(left[i] * gain * 1.12);
        right[i] = soft_clip(right[i] * gain * 1.12);
    }

    let mut final_peak = 1e-6f32;
    for i in 0..left.len() {
        final_peak = final_peak.max(left[i].abs()).max(right[i].abs());
    }

    let final_gain = 0.97 / final_peak;
    for i in 0..left.len() {
        left[i] *= final_gain;
        right[i] *= final_gain;
    }
}

fn write_wav_header(
    out: &mut impl Write,
    sample_rate: u32,
    channels: u16,
    bits_per_sample: u16,
    sample_frames: u32,
) -> io::Result<()> {
    let byte_rate = sample_rate * channels as u32 * bits_per_sample as u32 / 8;
    let block_align = channels * bits_per_sample / 8;
    let data_size = sample_frames * block_align as u32;
    let riff_size = 36 + data_size;

    out.write_all(b"RIFF")?;
    out.write_all(&riff_size.to_le_bytes())?;
    out.write_all(b"WAVE")?;

    out.write_all(b"fmt ")?;
    out.write_all(&16u32.to_le_bytes())?;
    out.write_all(&1u16.to_le_bytes())?;
    out.write_all(&channels.to_le_bytes())?;
    out.write_all(&sample_rate.to_le_bytes())?;
    out.write_all(&byte_rate.to_le_bytes())?;
    out.write_all(&block_align.to_le_bytes())?;
    out.write_all(&bits_per_sample.to_le_bytes())?;

    out.write_all(b"data")?;
    out.write_all(&data_size.to_le_bytes())?;

    Ok(())
}

fn write_wav(cfg: &Config, left: &[f32], right: &[f32]) -> io::Result<()> {
    let frames = left.len().min(right.len()) as u32;
    let file = File::create(&cfg.output)?;
    let mut out = BufWriter::new(file);

    write_wav_header(&mut out, cfg.sample_rate, 2, 16, frames)?;

    for i in 0..frames as usize {
        let l = (left[i].clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        let r = (right[i].clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        out.write_all(&l.to_le_bytes())?;
        out.write_all(&r.to_le_bytes())?;
    }

    out.flush()
}

fn instrument_name(instrument: Instrument) -> &'static str {
    match instrument {
        Instrument::Kick => "kick",
        Instrument::Snare => "snare",
        Instrument::Hat => "hat",
        Instrument::Bass => "bass",
        Instrument::Pad => "pad",
        Instrument::Lead => "lead",
    }
}

fn write_arrangement_json(path: &str, cfg: &Config, song: &Song) -> io::Result<()> {
    let mut counts = [0usize; 6];
    for event in &song.events {
        let idx = match event.instrument {
            Instrument::Kick => 0,
            Instrument::Snare => 1,
            Instrument::Hat => 2,
            Instrument::Bass => 3,
            Instrument::Pad => 4,
            Instrument::Lead => 5,
        };
        counts[idx] += 1;
    }

    let step_duration = 60.0 / cfg.bpm / 4.0;
    let total_steps = (cfg.seconds / step_duration).ceil() as usize;
    let total_bars = (total_steps / STEPS_PER_BAR).max(1);

    let mut sections = [0usize; 5];
    for bar in 0..=total_bars {
        let idx = match section_for_bar(bar, total_bars) {
            Section::Intro => 0,
            Section::Build => 1,
            Section::Drop => 2,
            Section::Break => 3,
            Section::Finale => 4,
        };
        sections[idx] += 1;
    }

    let mut json = String::new();
    let _ = writeln!(&mut json, "{{");
    let _ = writeln!(&mut json, "  \"style\": \"{}\",", cfg.style.as_str());
    let _ = writeln!(&mut json, "  \"seconds\": {:.3},", cfg.seconds);
    let _ = writeln!(&mut json, "  \"sample_rate\": {},", cfg.sample_rate);
    let _ = writeln!(&mut json, "  \"bpm\": {:.3},", cfg.bpm);
    let _ = writeln!(&mut json, "  \"swing\": {:.3},", cfg.swing);
    let _ = writeln!(&mut json, "  \"seed\": {},", cfg.seed);
    let _ = writeln!(&mut json, "  \"bars\": {},", total_bars);
    let _ = writeln!(&mut json, "  \"events_total\": {},", song.events.len());
    let _ = writeln!(
        &mut json,
        "  \"kick_triggers\": {},",
        song.kick_triggers.len()
    );
    let _ = writeln!(&mut json, "  \"section_bars\": {{");
    let _ = writeln!(&mut json, "    \"intro\": {},", sections[0]);
    let _ = writeln!(&mut json, "    \"build\": {},", sections[1]);
    let _ = writeln!(&mut json, "    \"drop\": {},", sections[2]);
    let _ = writeln!(&mut json, "    \"break\": {},", sections[3]);
    let _ = writeln!(&mut json, "    \"finale\": {}", sections[4]);
    let _ = writeln!(&mut json, "  }},");
    let _ = writeln!(&mut json, "  \"event_counts\": {{");
    let _ = writeln!(&mut json, "    \"kick\": {},", counts[0]);
    let _ = writeln!(&mut json, "    \"snare\": {},", counts[1]);
    let _ = writeln!(&mut json, "    \"hat\": {},", counts[2]);
    let _ = writeln!(&mut json, "    \"bass\": {},", counts[3]);
    let _ = writeln!(&mut json, "    \"pad\": {},", counts[4]);
    let _ = writeln!(&mut json, "    \"lead\": {}", counts[5]);
    let _ = writeln!(&mut json, "  }},");
    let _ = writeln!(&mut json, "  \"preview_events\": [");

    let preview = song.events.iter().take(64).collect::<Vec<_>>();
    for (idx, event) in preview.iter().enumerate() {
        let comma = if idx + 1 == preview.len() { "" } else { "," };
        let _ = writeln!(
            &mut json,
            "    {{\"instrument\":\"{}\",\"start_sec\":{:.4},\"end_sec\":{:.4},\"freq_hz\":{:.3},\"velocity\":{:.3},\"pan\":{:.3}}}{}",
            instrument_name(event.instrument),
            event.start_sample as f32 / cfg.sample_rate as f32,
            event.end_sample as f32 / cfg.sample_rate as f32,
            event.freq_hz,
            event.velocity,
            event.pan,
            comma
        );
    }
    let _ = writeln!(&mut json, "  ]");
    let _ = writeln!(&mut json, "}}");

    let mut out = BufWriter::new(File::create(path)?);
    out.write_all(json.as_bytes())?;
    out.flush()
}

fn render_song(cfg: &Config) -> io::Result<()> {
    let song = build_song(cfg);

    if let Some(path) = &cfg.arrangement_out {
        write_arrangement_json(path, cfg, &song)?;
        eprintln!("arrangement metadata -> {}", path);
    }

    eprintln!(
        "SonicLoom composing style={} bpm={} swing={} seconds={} seed={} events={}",
        cfg.style.as_str(),
        cfg.bpm,
        cfg.swing,
        cfg.seconds,
        cfg.seed,
        song.events.len()
    );

    let mut drums_l = vec![0.0f32; song.total_samples];
    let mut drums_r = vec![0.0f32; song.total_samples];
    let mut music_l = vec![0.0f32; song.total_samples];
    let mut music_r = vec![0.0f32; song.total_samples];

    let mut rendered = 0usize;
    for event in &song.events {
        let target = match event.instrument {
            Instrument::Kick | Instrument::Snare | Instrument::Hat => (&mut drums_l, &mut drums_r),
            _ => (&mut music_l, &mut music_r),
        };

        render_event(event, cfg.sample_rate as f32, cfg.seed, target.0, target.1);
        rendered += 1;

        if rendered % 200 == 0 || rendered == song.events.len() {
            let p = 100.0 * rendered as f32 / song.events.len().max(1) as f32;
            eprintln!(
                "synth progress {:>5.1}% ({}/{})",
                p,
                rendered,
                song.events.len()
            );
        }
    }

    apply_sidechain(
        &mut music_l,
        &mut music_r,
        &song.kick_triggers,
        cfg.sample_rate,
        cfg.style,
    );

    let mut left = vec![0.0f32; song.total_samples];
    let mut right = vec![0.0f32; song.total_samples];
    for i in 0..song.total_samples {
        left[i] = drums_l[i] + music_l[i];
        right[i] = drums_r[i] + music_r[i];
    }

    apply_ping_pong_delay(&mut left, &mut right, cfg);
    apply_reverb(&mut left, &mut right, cfg.sample_rate, cfg.style);
    master_bus(&mut left, &mut right);

    write_wav(cfg, &left, &right)
}

fn hash_u64(mut x: u64) -> u64 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    x ^ (x >> 33)
}

fn seed_from_time() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    hash_u64(nanos ^ 0x5150_F0C4_9912_ABCD)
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

    if let Err(err) = render_song(&cfg) {
        eprintln!("failed to render: {err}");
        std::process::exit(1);
    }

    println!(
        "SonicLoom wrote {} seconds @ {} Hz to {}",
        cfg.seconds, cfg.sample_rate, cfg.output
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_parser_handles_known_values() {
        assert!(matches!(Style::parse("neon"), Some(Style::Neon)));
        assert!(matches!(Style::parse("ambient"), Some(Style::Ambient)));
        assert!(matches!(Style::parse("fractal"), Some(Style::Fractal)));
        assert!(Style::parse("unknown").is_none());
    }

    #[test]
    fn midi_a4_is_440hz() {
        let hz = midi_to_freq(69);
        assert!((hz - 440.0).abs() < 0.01);
    }

    #[test]
    fn composition_is_deterministic_for_seed() {
        let cfg = Config {
            seconds: 8.0,
            sample_rate: 8_000,
            bpm: 120.0,
            swing: 0.1,
            seed: 123,
            style: Style::Neon,
            output: String::from("x.wav"),
            arrangement_out: None,
        };

        let a = build_song(&cfg);
        let b = build_song(&cfg);
        assert_eq!(a.events.len(), b.events.len());
        assert_eq!(a.kick_triggers.len(), b.kick_triggers.len());
        assert_eq!(a.total_samples, b.total_samples);
        assert_eq!(a.events[0].start_sample, b.events[0].start_sample);
        assert_eq!(a.events[0].instrument, b.events[0].instrument);
    }

    #[test]
    fn wav_header_has_riff_magic() {
        let mut bytes = Vec::new();
        write_wav_header(&mut bytes, 44_100, 2, 16, 1000).expect("header write failed");
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
    }
}
