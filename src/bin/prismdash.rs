use std::collections::VecDeque;
use std::io;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::prelude::*;
use ratatui::symbols;
use ratatui::widgets::{
    Axis, Block, Borders, Chart, Dataset, Gauge, GraphType, List, ListItem, Paragraph,
};

const HISTORY: usize = 220;
const GRID_W: usize = 48;
const GRID_H: usize = 16;
const MAX_EVENTS: usize = 14;
const SERVICE_NAMES: [&str; 8] = [
    "api-gateway",
    "auth",
    "inventory",
    "search",
    "recs",
    "checkout",
    "stream",
    "billing",
];

#[derive(Clone, Copy)]
struct Theme {
    name: &'static str,
    bg: Color,
    panel: Color,
    text: Color,
    muted: Color,
    accent_a: (u8, u8, u8),
    accent_b: (u8, u8, u8),
    success: Color,
    warn: Color,
    danger: Color,
    cold: (u8, u8, u8),
    hot: (u8, u8, u8),
}

const THEMES: [Theme; 3] = [
    Theme {
        name: "Arctic",
        bg: Color::Rgb(8, 13, 20),
        panel: Color::Rgb(20, 28, 41),
        text: Color::Rgb(230, 242, 255),
        muted: Color::Rgb(136, 157, 180),
        accent_a: (70, 190, 255),
        accent_b: (110, 255, 205),
        success: Color::Rgb(90, 220, 145),
        warn: Color::Rgb(255, 204, 102),
        danger: Color::Rgb(255, 105, 105),
        cold: (18, 43, 78),
        hot: (72, 237, 193),
    },
    Theme {
        name: "Solar",
        bg: Color::Rgb(21, 12, 7),
        panel: Color::Rgb(39, 23, 16),
        text: Color::Rgb(255, 240, 220),
        muted: Color::Rgb(194, 164, 136),
        accent_a: (255, 151, 58),
        accent_b: (255, 226, 86),
        success: Color::Rgb(141, 230, 140),
        warn: Color::Rgb(255, 177, 72),
        danger: Color::Rgb(255, 94, 94),
        cold: (64, 27, 12),
        hot: (255, 149, 48),
    },
    Theme {
        name: "Monochrome",
        bg: Color::Rgb(9, 9, 10),
        panel: Color::Rgb(24, 24, 27),
        text: Color::Rgb(240, 241, 243),
        muted: Color::Rgb(166, 169, 175),
        accent_a: (175, 182, 193),
        accent_b: (255, 255, 255),
        success: Color::Rgb(158, 236, 188),
        warn: Color::Rgb(252, 217, 136),
        danger: Color::Rgb(255, 140, 140),
        cold: (45, 45, 50),
        hot: (220, 220, 225),
    },
];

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

    fn next_f64(&mut self) -> f64 {
        self.next_f32() as f64
    }

    fn signed(&mut self) -> f64 {
        self.next_f64() * 2.0 - 1.0
    }
}

#[derive(Clone)]
struct Series {
    values: Vec<f64>,
    cursor: usize,
}

impl Series {
    fn new(size: usize, initial: f64) -> Self {
        Self {
            values: vec![initial; size],
            cursor: 0,
        }
    }

    fn push(&mut self, value: f64) {
        self.values[self.cursor] = value;
        self.cursor = (self.cursor + 1) % self.values.len();
    }

    fn average(&self) -> f64 {
        self.values.iter().sum::<f64>() / self.values.len() as f64
    }

    fn fill_points<F>(&self, out: &mut Vec<(f64, f64)>, mut map: F)
    where
        F: FnMut(f64) -> f64,
    {
        out.clear();
        if out.capacity() < self.values.len() {
            out.reserve(self.values.len() - out.capacity());
        }

        for i in 0..self.values.len() {
            let idx = (self.cursor + i) % self.values.len();
            out.push((i as f64, map(self.values[idx])));
        }
    }
}

#[derive(Clone, Copy)]
struct ModeProfile {
    label: &'static str,
    throughput_gain: f64,
    turbulence: f32,
    error_bias: f64,
    incident_focus: f32,
}

#[derive(Clone, Copy)]
enum Mode {
    Observe,
    Burst,
    Incident,
}

impl Mode {
    fn next(self) -> Self {
        match self {
            Self::Observe => Self::Burst,
            Self::Burst => Self::Incident,
            Self::Incident => Self::Observe,
        }
    }

    fn profile(self) -> ModeProfile {
        match self {
            Self::Observe => ModeProfile {
                label: "Observe",
                throughput_gain: 1.0,
                turbulence: 0.28,
                error_bias: 0.04,
                incident_focus: 0.0,
            },
            Self::Burst => ModeProfile {
                label: "Burst",
                throughput_gain: 1.22,
                turbulence: 0.53,
                error_bias: 0.22,
                incident_focus: 0.2,
            },
            Self::Incident => ModeProfile {
                label: "Incident Replay",
                throughput_gain: 0.74,
                turbulence: 0.86,
                error_bias: 0.88,
                incident_focus: 0.9,
            },
        }
    }
}

#[derive(Clone)]
struct HeatGrid {
    width: usize,
    height: usize,
    cells: Vec<f32>,
    scratch: Vec<f32>,
}

impl HeatGrid {
    fn new(width: usize, height: usize, rng: &mut Rng64) -> Self {
        let mut cells = vec![0.0; width * height];
        for value in &mut cells {
            *value = rng.next_f32() * 0.55;
        }

        Self {
            width,
            height,
            scratch: vec![0.0; width * height],
            cells,
        }
    }

    fn reseed(&mut self, rng: &mut Rng64) {
        for value in &mut self.cells {
            *value = rng.next_f32() * 0.65;
        }
    }

    fn idx(&self, x: usize, y: usize) -> usize {
        y * self.width + x
    }

    fn update(&mut self, t: f32, profile: ModeProfile, rng: &mut Rng64) {
        let w = self.width;
        let h = self.height;

        for y in 0..h {
            for x in 0..w {
                let xm = if x == 0 { w - 1 } else { x - 1 };
                let xp = (x + 1) % w;
                let ym = if y == 0 { h - 1 } else { y - 1 };
                let yp = (y + 1) % h;

                let idx = self.idx(x, y);
                let c = self.cells[idx];
                let n = self.cells[self.idx(x, ym)];
                let s = self.cells[self.idx(x, yp)];
                let e = self.cells[self.idx(xp, y)];
                let wv = self.cells[self.idx(xm, y)];
                let neighborhood = (n + s + e + wv) * 0.25;

                let wave_x = (x as f32 * 0.17 + t * (0.9 + profile.turbulence)).sin() * 0.5 + 0.5;
                let wave_y =
                    (y as f32 * 0.23 - t * (0.8 + profile.turbulence * 0.7)).cos() * 0.5 + 0.5;
                let ridge = wave_x * wave_y;

                let hotspot = if profile.incident_focus > 0.0 {
                    let cx = self.width as f32 * (0.32 + 0.2 * (t * 0.21).sin());
                    let cy = self.height as f32 * (0.45 + 0.24 * (t * 0.19).cos());
                    let dx = x as f32 - cx;
                    let dy = y as f32 - cy;
                    let dist = (dx * dx + dy * dy).sqrt();
                    ((10.0 - dist).max(0.0) / 10.0).powf(1.8) * profile.incident_focus
                } else {
                    0.0
                };

                let noise = (rng.next_f32() - 0.5) * (0.08 + profile.turbulence * 0.12);
                let next = c * 0.74 + neighborhood * 0.2 + ridge * 0.09 + hotspot * 0.24 + noise;
                self.scratch[idx] = next.clamp(0.0, 1.25);
            }
        }

        std::mem::swap(&mut self.cells, &mut self.scratch);
    }

    fn mean(&self) -> f32 {
        self.cells.iter().sum::<f32>() / self.cells.len() as f32
    }

    fn hotspot_ratio(&self, threshold: f32) -> f32 {
        let count = self.cells.iter().filter(|&&v| v > threshold).count();
        count as f32 / self.cells.len() as f32
    }
}

#[derive(Clone)]
struct Service {
    name: &'static str,
    qps: f64,
    latency_ms: f64,
    error_pct: f64,
    saturation: f64,
}

impl Service {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            qps: 1800.0,
            latency_ms: 22.0,
            error_pct: 0.06,
            saturation: 0.25,
        }
    }
}

struct App {
    start: Instant,
    sim_time: f32,
    render_tick: u64,
    mode: Mode,
    theme_idx: usize,
    paused: bool,
    should_quit: bool,
    target_fps: u16,
    sim_speed: f32,
    alert_level: u8,
    seed: u64,
    rng: Rng64,

    req_rate: f64,
    p95_ms: f64,
    error_pct: f64,
    saturation: f64,
    queue_depth: f64,
    burn_rate: f64,
    availability: f64,

    throughput_series: Series,
    latency_series: Series,
    error_series: Series,
    saturation_series: Series,
    frame_ms_series: Series,

    throughput_points: Vec<(f64, f64)>,
    latency_points: Vec<(f64, f64)>,
    error_points: Vec<(f64, f64)>,
    frame_points: Vec<(f64, f64)>,

    grid: HeatGrid,
    services: Vec<Service>,
    events: VecDeque<String>,

    last_frame_ms: f64,
    avg_frame_ms: f64,
}

impl App {
    fn new(seed: u64) -> Self {
        let mut rng = Rng64::new(seed ^ 0xD0A5_11F0_900D_BA5E);
        let grid = HeatGrid::new(GRID_W, GRID_H, &mut rng);

        let mut events = VecDeque::new();
        events.push_front(
            "[00:00] PrismDash online. Synthetic telemetry stream initialized.".to_string(),
        );
        events.push_front(
            "[00:00] Hint: press m to switch scenarios, t to switch palette.".to_string(),
        );

        Self {
            start: Instant::now(),
            sim_time: 0.0,
            render_tick: 0,
            mode: Mode::Observe,
            theme_idx: 0,
            paused: false,
            should_quit: false,
            target_fps: 60,
            sim_speed: 1.0,
            alert_level: 0,
            seed,
            rng,

            req_rate: 20_800.0,
            p95_ms: 32.0,
            error_pct: 0.08,
            saturation: 0.35,
            queue_depth: 24.0,
            burn_rate: 0.8,
            availability: 99.93,

            throughput_series: Series::new(HISTORY, 19_500.0),
            latency_series: Series::new(HISTORY, 36.0),
            error_series: Series::new(HISTORY, 0.08),
            saturation_series: Series::new(HISTORY, 0.34),
            frame_ms_series: Series::new(HISTORY, 16.6),

            throughput_points: Vec::with_capacity(HISTORY),
            latency_points: Vec::with_capacity(HISTORY),
            error_points: Vec::with_capacity(HISTORY),
            frame_points: Vec::with_capacity(HISTORY),

            grid,
            services: SERVICE_NAMES
                .iter()
                .map(|&name| Service::new(name))
                .collect(),
            events,

            last_frame_ms: 16.6,
            avg_frame_ms: 16.6,
        }
    }

    fn theme(&self) -> Theme {
        THEMES[self.theme_idx]
    }

    fn mode_profile(&self) -> ModeProfile {
        self.mode.profile()
    }

    fn uptime_secs(&self) -> u64 {
        self.start.elapsed().as_secs()
    }

    fn uptime_mmss(&self) -> String {
        let secs = self.uptime_secs();
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }

    fn actual_fps(&self) -> f64 {
        if self.avg_frame_ms <= 0.001 {
            0.0
        } else {
            1000.0 / self.avg_frame_ms
        }
    }

    fn record_frame(&mut self, frame: Duration) {
        let ms = frame.as_secs_f64() * 1000.0;
        self.last_frame_ms = ms;
        self.frame_ms_series.push(ms);
        self.avg_frame_ms = self.frame_ms_series.average();
    }

    fn cycle_theme(&mut self) {
        self.theme_idx = (self.theme_idx + 1) % THEMES.len();
        self.push_event(format!("Theme switched to {}.", self.theme().name));
    }

    fn cycle_mode(&mut self) {
        self.mode = self.mode.next();
        self.push_event(format!(
            "Scenario changed to {}.",
            self.mode_profile().label
        ));
    }

    fn adjust_speed(&mut self, delta: f32) {
        self.sim_speed = (self.sim_speed + delta).clamp(0.25, 3.0);
        self.push_event(format!("Simulation speed {:.2}x.", self.sim_speed));
    }

    fn adjust_fps(&mut self, delta: i16) {
        let next = (self.target_fps as i16 + delta).clamp(20, 240) as u16;
        self.target_fps = next;
        self.push_event(format!("Target refresh set to {} FPS.", self.target_fps));
    }

    fn reseed(&mut self) {
        self.seed = hash_u64(self.seed ^ self.render_tick ^ 0xBADC_0FFE_EE11_AA22);
        self.rng = Rng64::new(self.seed);
        self.grid.reseed(&mut self.rng);
        self.push_event(format!("Universe reseeded to {}.", self.seed));
    }

    fn push_event(&mut self, message: impl Into<String>) {
        let timestamp = self.uptime_mmss();
        self.events
            .push_front(format!("[{}] {}", timestamp, message.into()));
        while self.events.len() > MAX_EVENTS {
            self.events.pop_back();
        }
    }

    fn update(&mut self, dt: Duration) {
        self.render_tick = self.render_tick.wrapping_add(1);
        if self.paused {
            return;
        }

        let dt_sec = dt.as_secs_f32().clamp(0.001, 0.12) * self.sim_speed;
        self.sim_time += dt_sec;

        let profile = self.mode_profile();
        self.grid.update(self.sim_time, profile, &mut self.rng);

        let mean = self.grid.mean() as f64;
        let hotspots = self.grid.hotspot_ratio(0.82) as f64;
        let harmonic = ((self.sim_time as f64 * (0.76 + profile.turbulence as f64)).sin() * 0.5
            + 0.5)
            .clamp(0.0, 1.0);

        self.saturation = (0.22
            + mean * 0.86
            + hotspots * 0.72
            + harmonic * 0.11
            + profile.incident_focus as f64 * 0.22)
            .clamp(0.05, 1.35);

        self.queue_depth =
            (self.saturation.powf(2.3) * 170.0 + hotspots * 95.0 + self.rng.next_f64() * 16.0)
                .max(0.0);

        self.req_rate =
            (profile.throughput_gain * 28_500.0 * (1.0 - self.saturation * 0.5).max(0.04)
                + 1500.0 * (self.sim_time as f64 * 0.7).sin()
                + self.rng.signed() * 360.0)
                .max(650.0);

        self.p95_ms = (14.0
            + self.saturation.powf(3.0) * 330.0
            + self.queue_depth * 0.22
            + hotspots * 40.0
            + self.rng.next_f64() * 6.0)
            .max(5.0);

        self.error_pct = (0.02
            + profile.error_bias
            + (self.saturation - 0.72).max(0.0) * 4.8
            + hotspots * 2.1
            + self.rng.next_f64() * 0.08)
            .clamp(0.01, 15.0);

        self.availability = (100.0 - self.error_pct * 0.78).clamp(87.5, 99.999);
        self.burn_rate = (self.error_pct / 0.1).clamp(0.2, 120.0);

        self.throughput_series.push(self.req_rate);
        self.latency_series.push(self.p95_ms);
        self.error_series.push(self.error_pct);
        self.saturation_series.push(self.saturation);

        self.update_services();
        self.maybe_emit_events();
    }

    fn update_services(&mut self) {
        let profile = self.mode_profile();
        let base_qps = self.req_rate / self.services.len() as f64;

        for (idx, svc) in self.services.iter_mut().enumerate() {
            let phase = self.sim_time as f64 * 0.75 + idx as f64 * 0.95;
            let osc = phase.sin() * 0.5 + 0.5;
            let jitter = self.rng.signed() * 0.07;

            let target_qps = base_qps * (0.62 + osc * 0.82 + jitter);
            let target_latency = self.p95_ms * (0.62 + osc * 0.95) + idx as f64 * 1.3;
            let target_error = self.error_pct * (0.35 + osc * 1.2) + profile.error_bias * 0.2;
            let target_sat = self.saturation * (0.66 + osc * 0.58);

            let smooth = 0.16;
            svc.qps += (target_qps - svc.qps) * smooth;
            svc.latency_ms += (target_latency - svc.latency_ms) * smooth;
            svc.error_pct += (target_error - svc.error_pct) * smooth;
            svc.saturation += (target_sat - svc.saturation) * smooth;
        }
    }

    fn maybe_emit_events(&mut self) {
        if self.render_tick % 36 == 0 {
            let new_level = if self.error_pct > 2.4 || self.p95_ms > 210.0 {
                2
            } else if self.error_pct > 0.9 || self.p95_ms > 130.0 {
                1
            } else {
                0
            };

            if new_level != self.alert_level {
                self.alert_level = new_level;
                match self.alert_level {
                    2 => self.push_event(format!(
                        "Critical: p95 {:.0}ms, errors {:.2}% - rollback guard armed.",
                        self.p95_ms, self.error_pct
                    )),
                    1 => self.push_event(format!(
                        "Warning: saturation {:.0}% and queue depth {:.0} trending up.",
                        self.saturation * 100.0,
                        self.queue_depth
                    )),
                    _ => self.push_event(
                        "Stability recovered. Error budget burn back in normal bounds.",
                    ),
                }
            }
        }

        if self.render_tick % 220 == 0 {
            const MESSAGES: [&str; 6] = [
                "Canary deploy passed synthetic probes.",
                "Auto-scaler expanded one shard tier.",
                "Cache hit ratio crossed 97.9%.",
                "Read replica lag returned to baseline.",
                "Adaptive prefetch retuned under live load.",
                "Edge POP rebalance completed with no packet loss.",
            ];
            let idx = (self.rng.next_u64() as usize) % MESSAGES.len();
            self.push_event(MESSAGES[idx]);
        }
    }

    fn rebuild_points(&mut self) {
        self.throughput_series
            .fill_points(&mut self.throughput_points, |v| {
                (v / 32_000.0 * 100.0).clamp(0.0, 100.0)
            });
        self.latency_series
            .fill_points(&mut self.latency_points, |v| {
                (v / 360.0 * 100.0).clamp(0.0, 100.0)
            });
        self.error_series
            .fill_points(&mut self.error_points, |v| (v * 14.0).clamp(0.0, 100.0));
        self.frame_ms_series
            .fill_points(&mut self.frame_points, |v| (v * 2.4).clamp(0.0, 100.0));
    }
}

struct TerminalSession {
    terminal: Terminal<CrosstermBackend<io::Stdout>>,
}

impl TerminalSession {
    fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
        let backend = CrosstermBackend::new(stdout);
        let mut terminal = Terminal::new(backend)?;
        terminal.clear()?;
        Ok(Self { terminal })
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(
            self.terminal.backend_mut(),
            LeaveAlternateScreen,
            DisableMouseCapture
        );
        let _ = self.terminal.show_cursor();
    }
}

fn main() {
    if std::env::args().any(|arg| arg == "--help" || arg == "-h") {
        println!(
            "PrismDash: realtime TUI operations cockpit\n\
             Usage:\n\
               cargo run --release --bin prismdash\n\
             Controls in-app:\n\
               q quit | p pause | m mode | t theme | +/- fps | [ ] speed | r reseed"
        );
        return;
    }

    if let Err(err) = run() {
        eprintln!("prismdash error: {err}");
        std::process::exit(1);
    }
}

fn run() -> io::Result<()> {
    let mut session = TerminalSession::enter()?;
    let mut app = App::new(seed_from_time());
    app.rebuild_points();

    let mut last_frame_start = Instant::now();

    loop {
        let frame_start = Instant::now();

        while event::poll(Duration::from_millis(0))? {
            match event::read()? {
                Event::Key(key) => handle_key(&mut app, key),
                Event::Resize(_, _) => app.push_event("Viewport resized."),
                _ => {}
            }
        }

        if app.should_quit {
            break;
        }

        let dt = frame_start.saturating_duration_since(last_frame_start);
        last_frame_start = frame_start;

        app.update(dt);
        app.rebuild_points();

        session.terminal.draw(|frame| draw(frame, &app))?;

        let target = Duration::from_secs_f64(1.0 / app.target_fps as f64);
        let work_time = frame_start.elapsed();
        if work_time < target {
            thread::sleep(target - work_time);
        }
        app.record_frame(frame_start.elapsed());
    }

    Ok(())
}

fn handle_key(app: &mut App, key: KeyEvent) {
    if key.kind != KeyEventKind::Press {
        return;
    }

    match key.code {
        KeyCode::Char('q') | KeyCode::Esc => app.should_quit = true,
        KeyCode::Char('p') | KeyCode::Char(' ') => {
            app.paused = !app.paused;
            if app.paused {
                app.push_event("Paused simulation stream.");
            } else {
                app.push_event("Resumed simulation stream.");
            }
        }
        KeyCode::Char('t') => app.cycle_theme(),
        KeyCode::Char('m') => app.cycle_mode(),
        KeyCode::Char('+') | KeyCode::Char('=') => app.adjust_fps(10),
        KeyCode::Char('-') => app.adjust_fps(-10),
        KeyCode::Char(']') => app.adjust_speed(0.1),
        KeyCode::Char('[') => app.adjust_speed(-0.1),
        KeyCode::Char('r') => app.reseed(),
        KeyCode::Char('h') => app.push_event(
            "Controls: q quit | p pause | t theme | m mode | +/- fps | [ ] speed | r reseed",
        ),
        _ => {}
    }
}

fn draw(frame: &mut Frame<'_>, app: &App) {
    let theme = app.theme();

    frame.render_widget(
        Block::default().style(Style::default().bg(theme.bg)),
        frame.area(),
    );

    // Triage-first hierarchy: glanceable KPIs -> trend context -> topology/service details -> event timeline.
    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4),
            Constraint::Min(0),
            Constraint::Length(8),
        ])
        .split(frame.area());

    render_header(frame, root[0], app, theme);

    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(26),
            Constraint::Percentage(48),
            Constraint::Percentage(26),
        ])
        .split(root[1]);

    render_kpi_panel(frame, body[0], app, theme);

    let center = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(15), Constraint::Min(0)])
        .split(body[1]);

    render_trend_chart(frame, center[0], app, theme);
    render_heatmap(frame, center[1], app, theme);

    let right = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(16), Constraint::Min(0)])
        .split(body[2]);

    render_services(frame, right[0], app, theme);
    render_runtime_panel(frame, right[1], app, theme);

    let bottom = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(70), Constraint::Percentage(30)])
        .split(root[2]);

    render_events(frame, bottom[0], app, theme);
    render_controls(frame, bottom[1], app, theme);
}

fn render_header(frame: &mut Frame<'_>, area: Rect, app: &App, theme: Theme) {
    let profile = app.mode_profile();

    let title = gradient_title(
        "PRISMDASH  //  REALTIME OPERATIONS COCKPIT",
        app.render_tick,
        theme,
    );
    let status = Line::from(vec![
        Span::styled(
            format!("mode {}", profile.label),
            Style::default()
                .fg(rgb(theme.accent_a))
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  •  ", Style::default().fg(theme.muted)),
        Span::styled(
            format!("theme {}", theme.name),
            Style::default().fg(theme.text),
        ),
        Span::styled("  •  ", Style::default().fg(theme.muted)),
        Span::styled(
            format!("target {} fps", app.target_fps),
            Style::default().fg(theme.text),
        ),
        Span::styled("  •  ", Style::default().fg(theme.muted)),
        Span::styled(
            format!("actual {:>5.1} fps", app.actual_fps()),
            Style::default().fg(theme.success),
        ),
        Span::styled("  •  ", Style::default().fg(theme.muted)),
        Span::styled(
            format!("sim {:.2}x", app.sim_speed),
            Style::default().fg(theme.text),
        ),
        Span::styled("  •  ", Style::default().fg(theme.muted)),
        Span::styled(
            format!("uptime {}", app.uptime_mmss()),
            Style::default().fg(theme.text),
        ),
        if app.paused {
            Span::styled(
                "  •  PAUSED",
                Style::default().fg(theme.warn).add_modifier(Modifier::BOLD),
            )
        } else {
            Span::raw("")
        },
    ]);

    let paragraph = Paragraph::new(vec![title, status])
        .alignment(Alignment::Center)
        .style(Style::default().bg(theme.panel).fg(theme.text))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(theme.muted))
                .title(Span::styled(
                    " Live System ",
                    Style::default().fg(theme.muted),
                )),
        );

    frame.render_widget(paragraph, area);
}

fn render_kpi_panel(frame: &mut Frame<'_>, area: Rect, app: &App, theme: Theme) {
    let risk_latency = (app.p95_ms / 250.0).clamp(0.0, 1.0);
    let risk_error = (app.error_pct / 3.0).clamp(0.0, 1.0);
    let risk_sat = (app.saturation / 1.0).clamp(0.0, 1.0);
    let throughput_util = (app.req_rate / 30_000.0).clamp(0.0, 1.0);

    let lines = vec![
        metric_line(
            "Req/s",
            app.req_rate,
            30_000.0,
            throughput_util,
            theme,
            " req/s",
        ),
        metric_line("p95", app.p95_ms, 240.0, risk_latency, theme, " ms"),
        metric_line("Errors", app.error_pct, 3.0, risk_error, theme, " %"),
        metric_line(
            "Saturation",
            app.saturation * 100.0,
            100.0,
            risk_sat,
            theme,
            " %",
        ),
        Line::from(Span::raw("")),
        Line::from(vec![
            Span::styled("Availability", Style::default().fg(theme.muted)),
            Span::raw("  "),
            Span::styled(
                format!("{:>6.3}%", app.availability),
                Style::default()
                    .fg(if app.availability > 99.5 {
                        theme.success
                    } else if app.availability > 98.5 {
                        theme.warn
                    } else {
                        theme.danger
                    })
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            Span::styled("Burn rate", Style::default().fg(theme.muted)),
            Span::raw("     "),
            Span::styled(
                format!("{:>5.1}x", app.burn_rate),
                Style::default().fg(if app.burn_rate < 1.0 {
                    theme.success
                } else if app.burn_rate < 2.0 {
                    theme.warn
                } else {
                    theme.danger
                }),
            ),
        ]),
        Line::from(vec![
            Span::styled("Queue depth", Style::default().fg(theme.muted)),
            Span::raw("   "),
            Span::styled(
                format!("{:>5.0}", app.queue_depth),
                Style::default().fg(theme.text),
            ),
        ]),
    ];

    let panel = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(theme.muted))
            .style(Style::default().bg(theme.panel).fg(theme.text))
            .title(Span::styled(
                " Cognitive Summary ",
                Style::default().fg(rgb(theme.accent_b)),
            )),
    );
    frame.render_widget(panel, area);
}

fn render_trend_chart(frame: &mut Frame<'_>, area: Rect, app: &App, theme: Theme) {
    let datasets = vec![
        Dataset::default()
            .name("Throughput")
            .graph_type(GraphType::Line)
            .marker(symbols::Marker::Braille)
            .style(Style::default().fg(theme.success))
            .data(&app.throughput_points),
        Dataset::default()
            .name("Latency")
            .graph_type(GraphType::Line)
            .marker(symbols::Marker::Dot)
            .style(Style::default().fg(theme.warn))
            .data(&app.latency_points),
        Dataset::default()
            .name("Error")
            .graph_type(GraphType::Line)
            .marker(symbols::Marker::Braille)
            .style(Style::default().fg(theme.danger))
            .data(&app.error_points),
    ];

    let chart = Chart::new(datasets)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(theme.muted))
                .style(Style::default().bg(theme.panel).fg(theme.text))
                .title(Span::styled(
                    " Trend Field (normalized) ",
                    Style::default().fg(rgb(theme.accent_b)),
                )),
        )
        .x_axis(
            Axis::default()
                .style(Style::default().fg(theme.muted))
                .bounds([0.0, (HISTORY - 1) as f64])
                .labels(vec![
                    Span::styled("-history", Style::default().fg(theme.muted)),
                    Span::styled("now", Style::default().fg(theme.muted)),
                ]),
        )
        .y_axis(
            Axis::default()
                .style(Style::default().fg(theme.muted))
                .bounds([0.0, 100.0])
                .labels(vec![
                    Span::styled("0", Style::default().fg(theme.muted)),
                    Span::styled("50", Style::default().fg(theme.muted)),
                    Span::styled("100", Style::default().fg(theme.muted)),
                ]),
        );

    frame.render_widget(chart, area);
}

fn render_heatmap(frame: &mut Frame<'_>, area: Rect, app: &App, theme: Theme) {
    let mut lines = Vec::with_capacity(app.grid.height + 1);

    lines.push(Line::from(vec![
        Span::styled("thermal field", Style::default().fg(theme.muted)),
        Span::raw("  "),
        Span::styled("cold", Style::default().fg(rgb(theme.cold))),
        Span::raw(" ░▒▓█ "),
        Span::styled("hot", Style::default().fg(rgb(theme.hot))),
    ]));

    for y in 0..app.grid.height {
        let mut spans = Vec::with_capacity(app.grid.width);
        for x in 0..app.grid.width {
            let idx = app.grid.idx(x, y);
            let v = app.grid.cells[idx].clamp(0.0, 1.0);
            let color = lerp_rgb(theme.cold, theme.hot, v);
            let symbol = if v > 0.86 {
                "█"
            } else if v > 0.62 {
                "▓"
            } else if v > 0.35 {
                "▒"
            } else {
                "░"
            };
            spans.push(Span::styled(symbol, Style::default().fg(color)));
        }
        lines.push(Line::from(spans));
    }

    let paragraph = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(theme.muted))
            .style(Style::default().bg(theme.panel).fg(theme.text))
            .title(Span::styled(
                " Topology Heatmap ",
                Style::default().fg(rgb(theme.accent_b)),
            )),
    );

    frame.render_widget(paragraph, area);
}

fn render_services(frame: &mut Frame<'_>, area: Rect, app: &App, theme: Theme) {
    let items = app
        .services
        .iter()
        .map(|svc| {
            let status_color = if svc.error_pct > 1.8 || svc.latency_ms > 190.0 {
                theme.danger
            } else if svc.error_pct > 0.65 || svc.latency_ms > 110.0 {
                theme.warn
            } else {
                theme.success
            };

            let line = Line::from(vec![
                Span::styled("● ", Style::default().fg(status_color)),
                Span::styled(format!("{:<10}", svc.name), Style::default().fg(theme.text)),
                Span::styled(
                    format!(" qps {:>5.0}", svc.qps),
                    Style::default().fg(theme.muted),
                ),
                Span::styled(
                    format!("  p95 {:>4.0}ms", svc.latency_ms),
                    Style::default().fg(theme.muted),
                ),
                Span::styled(
                    format!("  err {:>4.2}%", svc.error_pct),
                    Style::default().fg(status_color),
                ),
            ]);
            ListItem::new(line)
        })
        .collect::<Vec<_>>();

    let list = List::new(items).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(theme.muted))
            .style(Style::default().bg(theme.panel).fg(theme.text))
            .title(Span::styled(
                " Service Graph ",
                Style::default().fg(rgb(theme.accent_b)),
            )),
    );

    frame.render_widget(list, area);
}

fn render_runtime_panel(frame: &mut Frame<'_>, area: Rect, app: &App, theme: Theme) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(6), Constraint::Min(0)])
        .split(area);

    let budget_ms = 1000.0 / app.target_fps as f64;
    let ratio = (app.last_frame_ms / budget_ms).clamp(0.0, 1.0);
    let gauge_color = if ratio < 0.65 {
        theme.success
    } else if ratio < 0.9 {
        theme.warn
    } else {
        theme.danger
    };

    let gauge = Gauge::default()
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(theme.muted))
                .style(Style::default().bg(theme.panel).fg(theme.text))
                .title(Span::styled(
                    " Frame Budget ",
                    Style::default().fg(theme.muted),
                )),
        )
        .gauge_style(Style::default().fg(gauge_color).bg(Color::Rgb(36, 36, 40)))
        .ratio(ratio)
        .label(format!(
            "{:>5.2}ms / {:>5.2}ms",
            app.last_frame_ms, budget_ms
        ));

    frame.render_widget(gauge, chunks[0]);

    let dataset = vec![
        Dataset::default()
            .name("frame ms")
            .graph_type(GraphType::Line)
            .marker(symbols::Marker::Braille)
            .style(Style::default().fg(rgb(theme.accent_a)))
            .data(&app.frame_points),
    ];

    let chart = Chart::new(dataset)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(theme.muted))
                .style(Style::default().bg(theme.panel).fg(theme.text))
                .title(Span::styled(
                    " Render Stability ",
                    Style::default().fg(rgb(theme.accent_b)),
                )),
        )
        .x_axis(Axis::default().bounds([0.0, (HISTORY - 1) as f64]))
        .y_axis(Axis::default().bounds([0.0, 100.0]).labels(vec![
            Span::styled("0", Style::default().fg(theme.muted)),
            Span::styled("100", Style::default().fg(theme.muted)),
        ]));

    frame.render_widget(chart, chunks[1]);
}

fn render_events(frame: &mut Frame<'_>, area: Rect, app: &App, theme: Theme) {
    let items = app
        .events
        .iter()
        .map(|entry| {
            ListItem::new(Line::from(Span::styled(
                entry,
                Style::default().fg(theme.text),
            )))
        })
        .collect::<Vec<_>>();

    let list = List::new(items).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(theme.muted))
            .style(Style::default().bg(theme.panel).fg(theme.text))
            .title(Span::styled(
                " Event Timeline ",
                Style::default().fg(rgb(theme.accent_b)),
            )),
    );

    frame.render_widget(list, area);
}

fn render_controls(frame: &mut Frame<'_>, area: Rect, app: &App, theme: Theme) {
    let text = vec![
        Line::from(vec![
            Span::styled(
                "q",
                Style::default().fg(theme.warn).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" quit  ", Style::default().fg(theme.muted)),
            Span::styled(
                "p",
                Style::default().fg(theme.warn).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" pause  ", Style::default().fg(theme.muted)),
            Span::styled(
                "m",
                Style::default().fg(theme.warn).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" mode  ", Style::default().fg(theme.muted)),
            Span::styled(
                "t",
                Style::default().fg(theme.warn).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" theme", Style::default().fg(theme.muted)),
        ]),
        Line::from(vec![
            Span::styled(
                "+/-",
                Style::default().fg(theme.warn).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" fps  ", Style::default().fg(theme.muted)),
            Span::styled(
                "[ ]",
                Style::default().fg(theme.warn).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" sim speed  ", Style::default().fg(theme.muted)),
            Span::styled(
                "r",
                Style::default().fg(theme.warn).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" reseed", Style::default().fg(theme.muted)),
        ]),
        Line::from(vec![
            Span::styled("Psychology:", Style::default().fg(rgb(theme.accent_b))),
            Span::styled(
                " top panels answer immediate triage questions.",
                Style::default().fg(theme.muted),
            ),
        ]),
        Line::from(vec![
            Span::styled(
                "What is broken now?",
                Style::default().fg(theme.warn).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                " then lower panels answer why and where.",
                Style::default().fg(theme.muted),
            ),
        ]),
        Line::from(vec![
            Span::styled("seed", Style::default().fg(theme.muted)),
            Span::raw(" "),
            Span::styled(format!("{}", app.seed), Style::default().fg(theme.text)),
        ]),
    ];

    let panel = Paragraph::new(text).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(theme.muted))
            .style(Style::default().bg(theme.panel).fg(theme.text))
            .title(Span::styled(
                " Controls ",
                Style::default().fg(rgb(theme.accent_b)),
            )),
    );

    frame.render_widget(panel, area);
}

fn metric_line(
    label: &str,
    value: f64,
    max: f64,
    risk_ratio: f64,
    theme: Theme,
    suffix: &str,
) -> Line<'static> {
    let meter = meter_bar((value / max).clamp(0.0, 1.0), 14);
    let color = if risk_ratio < 0.55 {
        theme.success
    } else if risk_ratio < 0.82 {
        theme.warn
    } else {
        theme.danger
    };

    Line::from(vec![
        Span::styled(format!("{:<10}", label), Style::default().fg(theme.muted)),
        Span::styled(meter, Style::default().fg(color)),
        Span::raw(" "),
        Span::styled(
            format!("{:>7.2}{}", value, suffix),
            Style::default().fg(theme.text),
        ),
    ])
}

fn meter_bar(ratio: f64, width: usize) -> String {
    let ratio = ratio.clamp(0.0, 1.0);
    let filled = (ratio * width as f64).round() as usize;
    let mut s = String::with_capacity(width);
    for i in 0..width {
        if i < filled {
            s.push('█');
        } else {
            s.push('░');
        }
    }
    s
}

fn gradient_title(text: &str, tick: u64, theme: Theme) -> Line<'static> {
    let mut spans = Vec::with_capacity(text.len());
    for (idx, ch) in text.chars().enumerate() {
        let phase = idx as f32 * 0.24 + tick as f32 * 0.09;
        let t = (phase.sin() * 0.5 + 0.5).powf(0.7);
        let color = lerp_rgb(theme.accent_a, theme.accent_b, t);
        spans.push(Span::styled(
            ch.to_string(),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ));
    }
    Line::from(spans)
}

fn rgb((r, g, b): (u8, u8, u8)) -> Color {
    Color::Rgb(r, g, b)
}

fn lerp_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let r = a.0 as f32 + (b.0 as f32 - a.0 as f32) * t;
    let g = a.1 as f32 + (b.1 as f32 - a.1 as f32) * t;
    let b = a.2 as f32 + (b.2 as f32 - a.2 as f32) * t;
    Color::Rgb(r.round() as u8, g.round() as u8, b.round() as u8)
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
    hash_u64(nanos ^ 0xA1E7_3000_5005_CAFE)
}
