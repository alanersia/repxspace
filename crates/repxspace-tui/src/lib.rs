use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Block, Borders, Cell, Paragraph, Row, Table, TableState},
};
use repxspace_core::{RepositoryRecord, UnpushedState, UpstreamState, WorkingTreeState, age};
use repxspace_workspace::{Filter, Sort, apply};
use std::{
    io::{self, Stdout},
    sync::mpsc::Receiver,
    time::{Duration, SystemTime},
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum UiError {
    #[error("terminal error: {0}")]
    Terminal(#[from] io::Error),
}

struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        execute!(io::stdout(), EnterAlternateScreen)?;
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }
}

pub fn run(records: Vec<RepositoryRecord>) -> Result<(), UiError> {
    let (_sender, receiver) = std::sync::mpsc::channel();
    run_with_updates(records, receiver)
}

pub fn run_with_updates(
    records: Vec<RepositoryRecord>,
    updates: Receiver<Vec<RepositoryRecord>>,
) -> Result<(), UiError> {
    let _guard = TerminalGuard::enter()?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    let mut app = App::new(records);
    let result = run_loop(&mut terminal, &mut app, &updates);
    terminal.show_cursor()?;
    result
}

struct App {
    records: Vec<RepositoryRecord>,
    visible: Vec<RepositoryRecord>,
    state: TableState,
    query: String,
    searching: bool,
    filter: Filter,
}

impl App {
    fn new(records: Vec<RepositoryRecord>) -> Self {
        let mut app = Self {
            records,
            visible: Vec::new(),
            state: TableState::default().with_selected(Some(0)),
            query: String::new(),
            searching: false,
            filter: Filter::All,
        };
        app.refresh();
        app
    }

    fn refresh(&mut self) {
        let selected_id = self
            .state
            .selected()
            .and_then(|index| self.visible.get(index))
            .map(|record| record.repository.id);
        self.visible = apply(
            &self.records,
            None,
            (!self.query.is_empty()).then_some(self.query.as_str()),
            self.filter,
            Sort::Name,
        );
        let selected = selected_id
            .and_then(|id| {
                self.visible
                    .iter()
                    .position(|record| record.repository.id == id)
            })
            .unwrap_or(0)
            .min(self.visible.len().saturating_sub(1));
        self.state
            .select((!self.visible.is_empty()).then_some(selected));
    }

    fn move_selection(&mut self, change: isize) {
        if self.visible.is_empty() {
            return;
        }
        let current = self.state.selected().unwrap_or(0);
        let next = current
            .saturating_add_signed(change)
            .min(self.visible.len() - 1);
        self.state.select(Some(next));
    }
}

fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    app: &mut App,
    updates: &Receiver<Vec<RepositoryRecord>>,
) -> Result<(), UiError> {
    loop {
        if let Ok(records) = updates.try_recv() {
            app.records = records;
            app.refresh();
        }
        terminal.draw(|frame| draw(frame, app))?;
        if !event::poll(Duration::from_millis(250))? {
            continue;
        }
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        if app.searching {
            match key.code {
                KeyCode::Esc | KeyCode::Enter => app.searching = false,
                KeyCode::Backspace => {
                    app.query.pop();
                    app.refresh();
                }
                KeyCode::Char(character) => {
                    app.query.push(character);
                    app.refresh();
                }
                _ => {}
            }
            continue;
        }
        match key.code {
            KeyCode::Char('q') => return Ok(()),
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => return Ok(()),
            KeyCode::Down | KeyCode::Char('j') => app.move_selection(1),
            KeyCode::Up | KeyCode::Char('k') => app.move_selection(-1),
            KeyCode::Char('g') => app.state.select((!app.visible.is_empty()).then_some(0)),
            KeyCode::Char('G') => app
                .state
                .select((!app.visible.is_empty()).then_some(app.visible.len() - 1)),
            KeyCode::Char('/') => app.searching = true,
            KeyCode::Esc => {
                app.query.clear();
                app.refresh();
            }
            KeyCode::Char('1') => {
                app.filter = Filter::All;
                app.refresh();
            }
            KeyCode::Char('2') => {
                app.filter = Filter::Dirty;
                app.refresh();
            }
            KeyCode::Char('3') => {
                app.filter = Filter::Behind;
                app.refresh();
            }
            KeyCode::Char('4') => {
                app.filter = Filter::Unpushed;
                app.refresh();
            }
            _ => {}
        }
    }
}

fn draw(frame: &mut ratatui::Frame<'_>, app: &mut App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(8),
            Constraint::Length(6),
            Constraint::Length(2),
        ])
        .split(frame.area());
    let widths = [
        Constraint::Percentage(28),
        Constraint::Percentage(18),
        Constraint::Percentage(20),
        Constraint::Percentage(20),
        Constraint::Percentage(14),
    ];
    let rows = app.visible.iter().map(|record| {
        Row::new(vec![
            Cell::from(record.repository.name.clone()),
            Cell::from(record.snapshot.branch.display_name().to_owned()),
            Cell::from(status_label(record)),
            Cell::from(sync_label(record)),
            Cell::from(commit_age(record)),
        ])
    });
    let header = Row::new(["REPOSITORY", "BRANCH", "STATUS", "SYNC", "LAST COMMIT"])
        .style(Style::default().add_modifier(Modifier::BOLD));
    let table = Table::new(rows, widths)
        .header(header)
        .row_highlight_style(
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("› ")
        .block(
            Block::default()
                .title(format!(
                    " Repository Workspace · {} repositories ",
                    app.visible.len()
                ))
                .borders(Borders::ALL),
        );
    frame.render_stateful_widget(table, chunks[0], &mut app.state);

    let detail = app
        .state
        .selected()
        .and_then(|index| app.visible.get(index))
        .map_or_else(
            || vec![Line::from("No repositories match the current view")],
            |record| {
                let snapshot = &record.snapshot;
                vec![
                    Line::from(format!(
                        "{} · {}",
                        record.workspace_name,
                        record.repository.path.display()
                    )),
                    Line::from(format!(
                        "Upstream: {} · remote: {}",
                        match &snapshot.branch {
                            repxspace_core::BranchState::Named { upstream, .. } =>
                                upstream.as_deref().unwrap_or("none"),
                            _ => "none",
                        },
                        snapshot.remote.primary.as_deref().unwrap_or("none")
                    )),
                    Line::from(format!(
                        "staged {} · modified {} · untracked {} · conflicts {} · stash {}",
                        snapshot.working_tree.staged,
                        snapshot.working_tree.modified,
                        snapshot.working_tree.untracked,
                        snapshot.working_tree.conflicted,
                        snapshot.stash_count
                    )),
                ]
            },
        );
    frame.render_widget(
        Paragraph::new(detail).block(Block::default().title(" Details ").borders(Borders::ALL)),
        chunks[1],
    );
    let mode = if app.searching {
        format!("Search: {}_", app.query)
    } else {
        format!(
            "1 all · 2 dirty · 3 behind · 4 unpushed · / search · j/k move · q quit{}",
            if app.query.is_empty() {
                String::new()
            } else {
                format!(" · query: {}", app.query)
            }
        )
    };
    frame.render_widget(Paragraph::new(mode), chunks[2]);
}

fn status_label(record: &RepositoryRecord) -> String {
    let status = &record.snapshot.working_tree;
    match status.state {
        WorkingTreeState::Clean => "✓ clean".into(),
        WorkingTreeState::Conflicted => format!("✕ conflicted {}", status.conflicted),
        WorkingTreeState::Unavailable => "! unavailable".into(),
        WorkingTreeState::Dirty if status.modified > 0 => format!("● modified {}", status.modified),
        WorkingTreeState::Dirty if status.staged > 0 => format!("● staged {}", status.staged),
        WorkingTreeState::Dirty => format!("● untracked {}", status.untracked),
    }
}

fn sync_label(record: &RepositoryRecord) -> String {
    let stale = if record.snapshot.remote.freshness.stale {
        " · stale"
    } else {
        ""
    };
    let value = match record.snapshot.upstream {
        UpstreamState::Synced => "✓ synced".into(),
        UpstreamState::Ahead { commits } => format!("↑ ahead {commits}"),
        UpstreamState::Behind { commits } => format!("↓ behind {commits}"),
        UpstreamState::Diverged { ahead, behind } => format!("↕ {ahead}/{behind}"),
        UpstreamState::NoUpstream => "? no upstream".into(),
        UpstreamState::UpstreamMissing => "? upstream missing".into(),
        UpstreamState::Unknown => match &record.snapshot.commits.unpushed {
            UnpushedState::Confirmed { count, .. } => format!("⇡ unpushed {count}"),
            _ => "? unknown".into(),
        },
    };
    format!("{value}{stale}")
}

fn commit_age(record: &RepositoryRecord) -> String {
    let Some(commit) = &record.snapshot.commits.head else {
        return "-".into();
    };
    let seconds = age(SystemTime::now(), commit.timestamp).as_secs();
    if seconds < 3_600 {
        format!("{}m", seconds / 60)
    } else if seconds < 86_400 {
        format!("{}h", seconds / 3_600)
    } else {
        format!("{}d", seconds / 86_400)
    }
}
