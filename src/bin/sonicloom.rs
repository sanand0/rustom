use std::env;
use std::fs::File;
use std::io::{self, BufWriter, Write};

#[derive(Debug, Clone)]
struct Config {
    seconds: f32,
    sample_rate: u32,
    output: String,
}

impl Config {
    fn parse() -> Result<Self, String> {
        let mut seconds = 8.0f32;
        let mut sample_rate = 44_100u32;
        let mut output = String::from("sonicloom.wav");

        let args: Vec<String> = env::args().skip(1).collect();
        let mut i = 0usize;
        while i < args.len() {
            match args[i].as_str() {
                "--seconds" => seconds = parse_value(&args, &mut i, "--seconds")?,
                "--sample-rate" => sample_rate = parse_value(&args, &mut i, "--sample-rate")?,
                "--output" => output = next_arg(&args, &mut i, "--output")?,
                "--help" | "-h" => return Err(usage().to_string()),
                flag => return Err(format!("Unknown flag: {flag}\n\n{}", usage())),
            }
            i += 1;
        }

        Ok(Self {
            seconds: seconds.clamp(1.0, 600.0),
            sample_rate: sample_rate.clamp(8_000, 192_000),
            output,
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
    "SonicLoom: procedural music synthesis in pure Rust\n\
     Usage:\n\
       cargo run --release --bin sonicloom -- [--seconds N] [--sample-rate N] [--output FILE]\n\
     Example:\n\
       cargo run --release --bin sonicloom -- --seconds 30 --sample-rate 48000 --output track.wav"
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

fn render_baseline_tone(cfg: &Config) -> io::Result<()> {
    let sample_frames = (cfg.seconds * cfg.sample_rate as f32) as u32;
    let file = File::create(&cfg.output)?;
    let mut out = BufWriter::new(file);

    write_wav_header(&mut out, cfg.sample_rate, 2, 16, sample_frames)?;

    let sr = cfg.sample_rate as f32;
    for i in 0..sample_frames {
        let t = i as f32 / sr;
        let fade = (1.0 - (t / cfg.seconds)).clamp(0.0, 1.0).powf(0.7);
        let sample =
            ((2.0 * std::f32::consts::PI * 220.0 * t).sin() * 0.18 * fade).clamp(-1.0, 1.0);
        let pcm = (sample * i16::MAX as f32) as i16;
        out.write_all(&pcm.to_le_bytes())?;
        out.write_all(&pcm.to_le_bytes())?;
    }

    out.flush()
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

    if let Err(err) = render_baseline_tone(&cfg) {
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
    fn wav_header_has_riff_magic() {
        let mut bytes = Vec::new();
        write_wav_header(&mut bytes, 44_100, 2, 16, 1000).expect("header write failed");
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
    }
}
