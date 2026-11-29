//! MailPilot terminal dashboard (ratatui + crossterm).
//!
//! * The terminal state is always restored: on normal exit, on errors (drop guard) and on
//!   panics (ratatui's panic hook installed by `try_init`).
//! * Redraws happen only after input, a finished background job, a resize or a status
//!   timeout — no busy animation.
//! * The dashboard is a trusted interface only when it runs in a real interactive
//!   terminal outside an AI agent; otherwise approvals and setting changes are disabled.

pub mod app;
pub mod editor;
pub mod theme;
pub mod ui;

use mailpilot_app::MailService;
use mailpilot_core::{MailPilotError, Result};
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Restore;
impl Drop for Restore {
    fn drop(&mut self) {
        ratatui::restore();
    }
}

/// Run the dashboard until the user quits. Must be called inside a multi-threaded tokio
/// runtime. `trusted` = human at an interactive terminal outside an AI agent.
pub async fn run(svc: Arc<MailService>, trusted: bool) -> Result<()> {
    let handle = tokio::runtime::Handle::current();
    tokio::task::block_in_place(move || run_blocking(svc, handle, trusted))
}

fn run_blocking(svc: Arc<MailService>, rt: tokio::runtime::Handle, trusted: bool) -> Result<()> {
    let mut terminal = ratatui::try_init()
        .map_err(|e| MailPilotError::internal(format!("Terminal kan niet worden geopend: {e}")))?;
    let _restore = Restore;
    let interval = Duration::from_secs(u64::from(svc.config().sync.interval_seconds.max(60)));
    let mut app = app::App::new(svc, rt, trusted);
    app.start();
    let mut last_sync = Instant::now();
    let mut dirty = true;
    while !app.quit {
        if dirty {
            terminal
                .draw(|f| ui::draw(f, &app))
                .map_err(|e| MailPilotError::internal(format!("Tekenen mislukt: {e}")))?;
            dirty = false;
        }
        if event::poll(Duration::from_millis(150))
            .map_err(|e| MailPilotError::internal(format!("Terminal: {e}")))?
        {
            match event::read().map_err(|e| MailPilotError::internal(format!("Terminal: {e}")))? {
                Event::Key(k) if k.kind == KeyEventKind::Press => {
                    app.on_key(k);
                    dirty = true;
                }
                Event::Resize(..) => dirty = true,
                _ => {}
            }
        }
        let before = app.busy;
        app.poll_jobs();
        if app.busy != before {
            dirty = true;
        }
        if let Some((_, _, at)) = &app.status
            && at.elapsed() > Duration::from_secs(12)
            && at.elapsed() < Duration::from_millis(12_200)
        {
            dirty = true;
        }
        if last_sync.elapsed() >= interval {
            last_sync = Instant::now();
            app.sync();
            dirty = true;
        }
    }
    Ok(())
}
