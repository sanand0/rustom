use std::io;
use std::time::Duration;

use crossterm::ExecutableCommand;
use crossterm::event::{self, Event, KeyCode};
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Alignment, Constraint, Direction, Layout};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

fn run() -> io::Result<()> {
    let mut stdout = io::stdout();
    enable_raw_mode()?;
    stdout.execute(EnterAlternateScreen)?;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    loop {
        terminal.draw(|frame| {
            let layout = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Length(3), Constraint::Min(0)])
                .split(frame.area());

            let header = Paragraph::new(Line::from(vec![
                Span::styled("PrismDash", Style::default().fg(Color::Cyan)),
                Span::raw("  |  Rust GPU-Terminal Dashboard Prototype"),
            ]))
            .alignment(Alignment::Center)
            .block(Block::default().borders(Borders::BOTTOM));

            let center = Paragraph::new("Scaffold ready. Press q to quit.")
                .alignment(Alignment::Center)
                .block(Block::default().borders(Borders::ALL).title("Status"));

            frame.render_widget(header, layout[0]);
            frame.render_widget(center, layout[1]);
        })?;

        if event::poll(Duration::from_millis(120))?
            && matches!(event::read()?, Event::Key(key) if key.code == KeyCode::Char('q'))
        {
            break;
        }
    }

    disable_raw_mode()?;
    io::stdout().execute(LeaveAlternateScreen)?;
    Ok(())
}

fn main() {
    if let Err(err) = run() {
        let _ = disable_raw_mode();
        let _ = io::stdout().execute(LeaveAlternateScreen);
        eprintln!("prismdash error: {err}");
        std::process::exit(1);
    }
}
