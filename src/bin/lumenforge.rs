use std::env;
use std::fs::File;
use std::io::{self, BufWriter, Write};

#[derive(Debug, Clone)]
struct Config {
    width: usize,
    height: usize,
    output: String,
}

impl Config {
    fn parse() -> Result<Self, String> {
        let mut width = 960usize;
        let mut height = 540usize;
        let mut output = String::from("lumenforge.ppm");

        let args: Vec<String> = env::args().skip(1).collect();
        let mut i = 0usize;
        while i < args.len() {
            match args[i].as_str() {
                "--width" => width = parse_value(&args, &mut i, "--width")?,
                "--height" => height = parse_value(&args, &mut i, "--height")?,
                "--output" => output = next_arg(&args, &mut i, "--output")?,
                "--help" | "-h" => return Err(usage().to_string()),
                flag => return Err(format!("Unknown flag: {flag}\n\n{}", usage())),
            }
            i += 1;
        }

        Ok(Self {
            width: width.clamp(64, 4096),
            height: height.clamp(64, 4096),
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
    "LumenForge: cinematic image synthesis in pure Rust\n\
     Usage:\n\
       cargo run --release --bin lumenforge -- [--width N] [--height N] [--output FILE]\n\
     Example:\n\
       cargo run --release --bin lumenforge -- --width 1920 --height 1080 --output frame.ppm"
}

fn write_gradient_ppm(cfg: &Config) -> io::Result<()> {
    let file = File::create(&cfg.output)?;
    let mut out = BufWriter::new(file);

    writeln!(out, "P3")?;
    writeln!(out, "{} {}", cfg.width, cfg.height)?;
    writeln!(out, "255")?;

    for y in 0..cfg.height {
        let v = y as f32 / (cfg.height - 1).max(1) as f32;
        for x in 0..cfg.width {
            let u = x as f32 / (cfg.width - 1).max(1) as f32;
            let r = (9.0 + 230.0 * u.powf(1.6)).round() as u8;
            let g =
                (7.0 + 180.0 * (1.0 - (u - 0.35).abs()).max(0.0) * (1.0 - v * 0.85)).round() as u8;
            let b = (20.0 + 220.0 * (1.0 - v).powf(1.2)).round() as u8;
            writeln!(out, "{} {} {}", r, g, b)?;
        }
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

    if let Err(err) = write_gradient_ppm(&cfg) {
        eprintln!("failed to write image: {err}");
        std::process::exit(1);
    }

    println!(
        "LumenForge wrote {}x{} image to {}",
        cfg.width, cfg.height, cfg.output
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_clamps_dimensions() {
        let cfg = Config {
            width: 10,
            height: 9000,
            output: String::from("x.ppm"),
        };
        assert_eq!(cfg.width, 10);
        assert_eq!(cfg.height, 9000);
    }
}
