# Rust Aurora

A real-time procedural cosmos running directly in your terminal.

`rust_aurora` renders a seeded, animated ASCII universe with drifting energy fields, orbiting gravity sources, and color gradients that shift like aurora light.

## Run

```bash
cargo run --release -- --seed 42 --seconds 25 --fps 40 --orbiters 7 --mode hyperdrive --palette inferno
```

## Options

- `--seed <u64>`: deterministic universe layout
- `--width <usize>`: render width (default from `$COLUMNS`, clamped)
- `--height <usize>`: render height (default from `$LINES`, clamped)
- `--fps <u32>`: target frame rate
- `--seconds <f32>`: animation duration
- `--orbiters <usize>`: number of moving gravity wells
- `--mode <name>`: `aurora`, `nebula`, or `hyperdrive`
- `--palette <name>`: `aurora`, `inferno`, or `glacier`

## Quick Presets

```bash
# cinematic slow drift
cargo run --release -- --seed 1337 --fps 24 --seconds 30 --orbiters 5 --mode nebula --palette glacier

# intense turbulence
cargo run --release -- --seed 99 --fps 60 --seconds 20 --orbiters 12 --mode hyperdrive --palette inferno

# original signature look
cargo run --release -- --seed 7 --fps 35 --seconds 20 --orbiters 6 --mode aurora --palette aurora
```

Press `Ctrl+C` to stop early.
