//! Rendering. All text from mail servers arrives pre-sanitised in the views; anything else
//! (drafts, actions) is sanitised here before display.

use crate::app::{App, Level, Modal, NAV, Screen};
use crate::editor::TextField;
use crate::theme::{self, Theme};
use mailpilot_core::approval::{ActionStatus, preview_nl};
use mailpilot_core::policy::SecurityMode;
use mailpilot_core::sanitize::for_terminal_line;
use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{
    Block, Borders, Cell, Clear, List, ListItem, ListState, Padding, Paragraph, Row, Sparkline,
    Table, TableState, Wrap,
};

/// Below this width the sidebar is hidden (compact mode).
pub const COMPACT_WIDTH: u16 = 90;

fn block<'a>(t: &Theme, title: &str, focus: bool) -> Block<'a> {
    Block::bordered()
        .border_set(t.border_set())
        .border_style(t.border(focus))
        .title(Line::from(Span::styled(format!(" {title} "), t.title())))
        .style(t.panel())
        .padding(Padding::horizontal(1))
}

fn short_date(iso: &Option<String>) -> String {
    let Some(s) = iso else { return String::new() };
    let Ok(ts) = s.parse::<jiff::Timestamp>() else {
        return String::new();
    };
    let tz = jiff::tz::TimeZone::system();
    let local = ts.to_zoned_datetime(tz.clone());
    let today = jiff::Timestamp::now().to_zoned_datetime(tz);
    if local.date() == today.date() {
        local.strftime("%H:%M").to_string()
    } else {
        local.strftime("%d-%m").to_string()
    }
}

fn mode_color(m: SecurityMode) -> ratatui::style::Color {
    match m {
        SecurityMode::Observer => theme::ACCENT,
        SecurityMode::Draft => theme::EMERALD,
        SecurityMode::Approval => theme::AMBER,
        SecurityMode::Automation => theme::RED,
    }
}

pub fn draw(f: &mut Frame<'_>, app: &App) {
    let t = &app.theme;
    let area = f.area();
    f.render_widget(Block::default().style(t.base()), area);
    if area.width < 30 || area.height < 8 {
        f.render_widget(
            Paragraph::new("Venster te klein voor MailPilot.").style(t.warn()),
            area,
        );
        return;
    }
    let rows = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(4),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .split(area);
    header(f, app, rows[0]);
    let compact = area.width < COMPACT_WIDTH;
    if compact {
        content(f, app, rows[1]);
    } else {
        let cols = Layout::horizontal([Constraint::Length(24), Constraint::Min(40)]).split(rows[1]);
        sidebar(f, app, cols[0]);
        content(f, app, cols[1]);
    }
    status_line(f, app, rows[2]);
    footer(f, app, rows[3], compact);
    if let Some(m) = &app.modal {
        modal(f, app, m, area);
    }
}

fn header(f: &mut Frame<'_>, app: &App, area: Rect) {
    let t = &app.theme;
    let cfg = app.svc.config();
    let mode = cfg.security.mode;
    let b = Block::bordered()
        .border_set(t.border_set())
        .border_style(t.border(false))
        .style(t.panel());
    let inner = b.inner(area);
    f.render_widget(b, area);
    let right_w = (mode.label_nl().chars().count()
        + cfg.privacy.profile.label_nl().chars().count()
        + 8) as u16;
    let cols = Layout::horizontal([Constraint::Min(10), Constraint::Length(right_w)]).split(inner);
    let user = cfg.application.user_name.clone().unwrap_or_default();
    let left = Line::from(vec![
        Span::styled(" MAILPILOT ", t.badge(theme::ACCENT)),
        Span::raw("  "),
        Span::styled("Your inbox. Your conversation.", t.muted()),
        Span::raw("   "),
        Span::styled(for_terminal_line(&user, 40), t.text()),
    ]);
    f.render_widget(Paragraph::new(left), cols[0]);
    let busy = if app.busy > 0 { "⟳ " } else { "" };
    let right = Line::from(vec![
        Span::styled(busy, t.accent()),
        Span::styled(format!(" {} ", mode.label_nl()), t.badge(mode_color(mode))),
        Span::raw(" "),
        Span::styled(format!(" {} ", cfg.privacy.profile.label_nl()), t.muted()),
    ])
    .alignment(Alignment::Right);
    f.render_widget(Paragraph::new(right), cols[1]);
}

fn sidebar(f: &mut Frame<'_>, app: &App, area: Rect) {
    let t = &app.theme;
    let rows = Layout::vertical([
        Constraint::Length((app.accounts.len() as u16 + 3).min(10)),
        Constraint::Min(6),
    ])
    .split(area);
    let mut acc: Vec<Line> = app
        .accounts
        .iter()
        .map(|a| {
            let st = app
                .account_status
                .iter()
                .find(|(id, _)| id == a.id.as_str())
                .and_then(|(_, s)| *s);
            let (sym, style) = match st {
                Some(true) => (t.dot(), t.ok()),
                Some(false) => (t.dot(), t.danger()),
                None => (t.hollow(), t.muted()),
            };
            let selected = app.account_filter.as_ref() == Some(&a.id);
            Line::from(vec![
                Span::styled(format!("{sym} "), style),
                Span::styled(
                    for_terminal_line(&a.display_name, 16),
                    if selected { t.bold() } else { t.text() },
                ),
            ])
        })
        .collect();
    if acc.is_empty() {
        acc.push(Line::styled("Geen accounts", t.muted()));
        acc.push(Line::styled("mailpilot setup", t.accent()));
    }
    f.render_widget(
        Paragraph::new(acc).block(block(t, "ACCOUNTS", false)),
        rows[0],
    );

    let pending = app
        .actions
        .iter()
        .filter(|a| a.status == ActionStatus::AwaitingApproval)
        .count();
    let items: Vec<ListItem> = NAV
        .iter()
        .enumerate()
        .map(|(i, (s, label))| {
            let active = *s == app.screen || (app.screen == Screen::Detail && *s == Screen::Inbox);
            let mut spans = vec![
                Span::styled(format!("{} ", i + 1), t.muted()),
                Span::styled(*label, if active { t.bold() } else { t.text() }),
            ];
            if *s == Screen::Approvals && pending > 0 {
                spans.push(Span::styled(format!(" {pending}"), t.warn()));
            }
            if *s == Screen::Drafts && !app.drafts.is_empty() {
                spans.push(Span::styled(format!(" {}", app.drafts.len()), t.muted()));
            }
            ListItem::new(Line::from(spans))
        })
        .collect();
    let mut state = ListState::default().with_selected(Some(app.nav_sel));
    let list = List::new(items)
        .block(block(t, "NAVIGATIE", app.sidebar_focus))
        .highlight_style(if app.sidebar_focus {
            t.selected()
        } else {
            Style::default()
        })
        .highlight_symbol(if app.sidebar_focus { t.arrow() } else { " " });
    f.render_stateful_widget(list, rows[1], &mut state);
}

fn content(f: &mut Frame<'_>, app: &App, area: Rect) {
    match app.screen {
        Screen::Dashboard => dashboard(f, app, area),
        Screen::Inbox => inbox(f, app, area, "INBOX", 0),
        Screen::Detail => detail(f, app, area),
        Screen::Drafts => drafts(f, app, area),
        Screen::Approvals => approvals(f, app, area),
        Screen::Followups => followups(f, app, area),
        Screen::Statistics => statistics(f, app, area),
        Screen::Security => security(f, app, area),
        Screen::Settings => settings(f, app, area),
    }
}

fn kpi(t: &Theme, label: &str, value: String, style: Style) -> Vec<Line<'static>> {
    vec![
        Line::styled(label.to_owned(), t.muted()),
        Line::styled(value, style.add_modifier(Modifier::BOLD)),
    ]
}

fn dashboard(f: &mut Frame<'_>, app: &App, area: Rect) {
    let t = &app.theme;
    let rows = Layout::vertical([
        Constraint::Length(5),
        Constraint::Min(6),
        Constraint::Length(8),
    ])
    .split(area);
    let unread = app.inbox.iter().filter(|m| m.unread).count();
    let pending = app
        .actions
        .iter()
        .filter(|a| a.status == ActionStatus::AwaitingApproval)
        .count();
    let unknown = app
        .actions
        .iter()
        .filter(|a| a.status == ActionStatus::UnknownOutcome)
        .count();
    let cards = Layout::horizontal([Constraint::Ratio(1, 5); 5]).split(rows[0]);
    let items = [
        (
            "Ongelezen",
            unread.to_string(),
            if unread > 0 { t.accent() } else { t.text() },
        ),
        ("Concepten", app.drafts.len().to_string(), t.text()),
        (
            "Goedkeuringen",
            pending.to_string(),
            if pending > 0 { t.warn() } else { t.ok() },
        ),
        ("Opvolging", app.followups.len().to_string(), t.text()),
        ("Onbeantwoord", app.unanswered.len().to_string(), t.text()),
    ];
    for (i, (label, value, style)) in items.into_iter().enumerate() {
        let card = Block::bordered()
            .border_set(t.border_set())
            .border_style(t.border(false))
            .style(t.panel())
            .padding(Padding::horizontal(1));
        f.render_widget(
            Paragraph::new(kpi(t, label, value, style)).block(card),
            cards[i],
        );
    }
    inbox(f, app, rows[1], "RECENT", 0);
    let bottom =
        Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)]).split(rows[2]);
    activity(f, app, bottom[0]);
    let mut lines = vec![];
    let sec = app.security.as_ref();
    lines.push(Line::from(vec![
        Span::styled("Wachtwoordopslag ", t.muted()),
        match sec {
            Some(s) if s.credential_store_ok => {
                Span::styled(for_terminal_line(&s.credential_store, 30), t.ok())
            }
            Some(s) => Span::styled(for_terminal_line(&s.credential_store, 30), t.danger()),
            None => Span::styled("…", t.muted()),
        },
    ]));
    lines.push(Line::from(vec![
        Span::styled("Auditlog         ", t.muted()),
        match sec {
            Some(s) if s.audit_chain_ok => {
                Span::styled(format!("intact ({})", s.audit_entries), t.ok())
            }
            Some(_) => Span::styled("BESCHADIGD", t.danger()),
            None => Span::styled("…", t.muted()),
        },
    ]));
    if unknown > 0 {
        lines.push(Line::styled(
            format!("{} {unknown} actie(s) met onbekende uitkomst", t.warn_sym()),
            t.warn(),
        ));
    }
    lines.push(Line::from(vec![
        Span::styled("Laatste sync     ", t.muted()),
        Span::styled(
            app.last_sync
                .as_deref()
                .map(|s| short_date(&Some(s.to_owned())))
                .unwrap_or_else(|| "nog niet".into()),
            t.text(),
        ),
    ]));
    if !app.trusted {
        lines.push(Line::styled(
            "Goedkeuren uitgeschakeld (geen vertrouwde terminal)",
            t.warn(),
        ));
    }
    f.render_widget(
        Paragraph::new(lines).block(block(t, "STATUS", false)),
        bottom[1],
    );
}

fn activity(f: &mut Frame<'_>, app: &App, area: Rect) {
    let t = &app.theme;
    let b = block(t, "ACTIVITEIT (14 dagen)", false);
    let inner = b.inner(area);
    f.render_widget(b, area);
    let Some(s) = &app.stats else {
        f.render_widget(
            Paragraph::new("Nog geen gegevens. Druk op S om te synchroniseren.").style(t.muted()),
            inner,
        );
        return;
    };
    if s.days.is_empty() {
        f.render_widget(
            Paragraph::new("Nog geen gegevens. Druk op S om te synchroniseren.").style(t.muted()),
            inner,
        );
        return;
    }
    let data: Vec<u64> = s.days.iter().map(|d| d.received + d.sent).collect();
    let rows = Layout::vertical([Constraint::Min(2), Constraint::Length(1)]).split(inner);
    f.render_widget(Sparkline::default().data(&data).style(t.accent()), rows[0]);
    let total_r: u64 = s.days.iter().map(|d| d.received).sum();
    let total_s: u64 = s.days.iter().map(|d| d.sent).sum();
    f.render_widget(
        Paragraph::new(Line::styled(
            format!("{total_r} ontvangen · {total_s} verzonden"),
            t.muted(),
        )),
        rows[1],
    );
}

fn inbox(f: &mut Frame<'_>, app: &App, area: Rect, title: &str, _offset: usize) {
    let t = &app.theme;
    let mut title = title.to_owned();
    if let Some(q) = &app.search {
        title = format!("{title} — zoeken: {}", for_terminal_line(q, 30));
    }
    if let Some(a) = &app.account_filter {
        title = format!("{title} — {a}");
    }
    let width = area.width.saturating_sub(4) as usize;
    let subject_w = width.saturating_sub(6 + 2 + 20 + 2 + 3 + 12).max(10);
    let rows: Vec<Row> = app
        .inbox
        .iter()
        .map(|m| {
            let from = m
                .from
                .as_ref()
                .map(|a| a.name.clone().unwrap_or_else(|| a.email.clone()))
                .unwrap_or_default();
            let style = if m.unread { t.bold() } else { t.text() };
            Row::new(vec![
                Cell::from(Span::styled(
                    if m.unread { t.dot() } else { " " },
                    t.accent(),
                )),
                Cell::from(Span::styled(short_date(&m.date), t.muted())),
                Cell::from(Span::styled(for_terminal_line(&from, 20), style)),
                Cell::from(Span::styled(
                    if m.has_attachments { t.clip() } else { " " },
                    t.muted(),
                )),
                Cell::from(Span::styled(
                    for_terminal_line(&m.subject, subject_w),
                    style,
                )),
                Cell::from(Span::styled(for_terminal_line(&m.account, 12), t.muted())),
            ])
        })
        .collect();
    let empty = rows.is_empty();
    let table = Table::new(
        rows,
        [
            Constraint::Length(1),
            Constraint::Length(5),
            Constraint::Length(20),
            Constraint::Length(1),
            Constraint::Min(10),
            Constraint::Length(12),
        ],
    )
    .block(block(
        t,
        &title,
        !app.sidebar_focus && matches!(app.screen, Screen::Inbox),
    ))
    .row_highlight_style(t.selected())
    .column_spacing(1);
    let mut state = TableState::default().with_selected(Some(app.inbox_sel));
    if empty {
        let msg = if app.accounts.is_empty() {
            "Nog geen accounts. Voer 'mailpilot setup' uit in een terminal."
        } else if app.busy > 0 {
            "Laden…"
        } else {
            "Geen berichten."
        };
        f.render_widget(
            Paragraph::new(msg)
                .style(t.muted())
                .block(block(t, &title, false)),
            area,
        );
    } else {
        f.render_stateful_widget(table, area, &mut state);
    }
}

fn detail(f: &mut Frame<'_>, app: &App, area: Rect) {
    let t = &app.theme;
    let Some(v) = &app.detail else {
        f.render_widget(
            Paragraph::new("Bericht laden…")
                .style(t.muted())
                .block(block(t, "BERICHT", true)),
            area,
        );
        return;
    };
    let s = &v.summary;
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::styled(s.subject.clone(), t.bold()));
    let from = s.from.as_ref();
    lines.push(Line::from(vec![
        Span::styled("Van:      ", t.muted()),
        Span::styled(
            from.and_then(|a| a.name.clone()).unwrap_or_default(),
            t.text(),
        ),
        Span::styled(
            format!(" <{}>", from.map(|a| a.email.clone()).unwrap_or_default()),
            t.accent(),
        ),
    ]));
    if let Some(rt) = v.reply_to.first()
        && from.is_some_and(|f| !f.email.eq_ignore_ascii_case(&rt.email))
    {
        lines.push(Line::from(vec![
            Span::styled("Reply-To: ", t.muted()),
            Span::styled(format!("{} (wijkt af)", rt.email), t.warn()),
        ]));
    }
    lines.push(Line::from(vec![
        Span::styled("Aan:      ", t.muted()),
        Span::styled(
            s.to.iter()
                .map(|a| a.email.clone())
                .collect::<Vec<_>>()
                .join(", "),
            t.text(),
        ),
    ]));
    if !v.cc.is_empty() {
        lines.push(Line::from(vec![
            Span::styled("CC:       ", t.muted()),
            Span::styled(
                v.cc.iter()
                    .map(|a| a.email.clone())
                    .collect::<Vec<_>>()
                    .join(", "),
                t.text(),
            ),
        ]));
    }
    lines.push(Line::from(vec![
        Span::styled("Datum:    ", t.muted()),
        Span::styled(s.date.clone().unwrap_or_default(), t.text()),
        Span::styled(format!("   account {}", s.account), t.muted()),
    ]));
    for a in &v.attachments {
        lines.push(Line::from(vec![
            Span::styled(format!("{} ", t.clip()), t.muted()),
            Span::styled(
                a.filename.clone().unwrap_or_else(|| "(naamloos)".into()),
                t.text(),
            ),
            Span::styled(
                format!("  {} · {} bytes", a.mime_type, a.size.unwrap_or(0)),
                t.muted(),
            ),
        ]));
    }
    for sig in &v.security_signals {
        let style = match sig.severity {
            mailpilot_core::phishing::Severity::High => t.danger(),
            mailpilot_core::phishing::Severity::Warning => t.warn(),
            mailpilot_core::phishing::Severity::Info => t.muted(),
        };
        lines.push(Line::styled(
            format!("{} {}", t.warn_sym(), sig.message),
            style,
        ));
    }
    lines.push(Line::styled(
        "─".repeat(area.width.saturating_sub(4) as usize),
        t.muted(),
    ));
    let body = v
        .body
        .clone()
        .unwrap_or_else(|| "(geen tekstinhoud)".into());
    for l in body.lines() {
        lines.push(Line::styled(l.to_owned(), t.text()));
    }
    lines.push(Line::styled(
        "Externe afbeeldingen, links en scripts worden nooit automatisch geladen.",
        t.muted(),
    ));
    f.render_widget(
        Paragraph::new(Text::from(lines))
            .wrap(Wrap { trim: false })
            .scroll((app.detail_scroll, 0))
            .block(block(t, "BERICHT", true)),
        area,
    );
}

fn drafts(f: &mut Frame<'_>, app: &App, area: Rect) {
    let t = &app.theme;
    let cols =
        Layout::horizontal([Constraint::Percentage(45), Constraint::Percentage(55)]).split(area);
    let rows: Vec<Row> = app
        .drafts
        .iter()
        .map(|d| {
            Row::new(vec![
                Cell::from(Span::styled(
                    d.updated_at.strftime("%d-%m %H:%M").to_string(),
                    t.muted(),
                )),
                Cell::from(Span::styled(
                    for_terminal_line(d.draft.account.as_str(), 10),
                    t.muted(),
                )),
                Cell::from(Span::styled(
                    for_terminal_line(&d.draft.subject, 40),
                    t.text(),
                )),
            ])
        })
        .collect();
    if rows.is_empty() {
        f.render_widget(
            Paragraph::new("Geen concepten. Druk op N voor een nieuw concept.")
                .style(t.muted())
                .block(block(t, "CONCEPTEN", true)),
            cols[0],
        );
    } else {
        let table = Table::new(
            rows,
            [
                Constraint::Length(11),
                Constraint::Length(10),
                Constraint::Min(10),
            ],
        )
        .block(block(t, "CONCEPTEN", true))
        .row_highlight_style(t.selected());
        f.render_stateful_widget(
            table,
            cols[0],
            &mut TableState::default().with_selected(Some(app.drafts_sel)),
        );
    }
    let preview = app.drafts.get(app.drafts_sel).map(|d| {
        let mut l = vec![
            Line::from(vec![
                Span::styled("Van:       ", t.muted()),
                Span::styled(d.draft.from.email.clone(), t.text()),
            ]),
            Line::from(vec![
                Span::styled("Aan:       ", t.muted()),
                Span::styled(
                    d.draft
                        .to
                        .iter()
                        .map(|a| a.email.clone())
                        .collect::<Vec<_>>()
                        .join(", "),
                    t.text(),
                ),
            ]),
            Line::from(vec![
                Span::styled("Onderwerp: ", t.muted()),
                Span::styled(
                    mailpilot_core::sanitize::visible_line(&d.draft.subject),
                    t.bold(),
                ),
            ]),
            Line::raw(""),
        ];
        for line in mailpilot_core::sanitize::visible(&d.draft.body_text)
            .lines()
            .take(200)
        {
            l.push(Line::styled(line.to_owned(), t.text()));
        }
        l
    });
    f.render_widget(
        Paragraph::new(preview.unwrap_or_default())
            .wrap(Wrap { trim: false })
            .block(block(t, "VOORBEELD", false)),
        cols[1],
    );
}

fn approvals(f: &mut Frame<'_>, app: &App, area: Rect) {
    let t = &app.theme;
    let cols =
        Layout::horizontal([Constraint::Percentage(38), Constraint::Percentage(62)]).split(area);
    let rows: Vec<Row> = app
        .actions
        .iter()
        .map(|a| {
            let st = match a.status {
                ActionStatus::AwaitingApproval => t.warn(),
                ActionStatus::UnknownOutcome => t.danger(),
                _ => t.muted(),
            };
            Row::new(vec![
                Cell::from(Span::styled(t.dot(), st)),
                Cell::from(Span::styled(a.kind.label_nl(), t.text())),
                Cell::from(Span::styled(
                    for_terminal_line(a.account.as_str(), 10),
                    t.muted(),
                )),
            ])
        })
        .collect();
    if rows.is_empty() {
        f.render_widget(
            Paragraph::new("Er wachten geen acties op goedkeuring.")
                .style(t.muted())
                .block(block(t, "GOEDKEURINGEN", true)),
            cols[0],
        );
    } else {
        let table = Table::new(
            rows,
            [
                Constraint::Length(1),
                Constraint::Min(12),
                Constraint::Length(10),
            ],
        )
        .block(block(t, "GOEDKEURINGEN  ● wacht  ● onzeker", true))
        .row_highlight_style(t.selected());
        f.render_stateful_widget(
            table,
            cols[0],
            &mut TableState::default().with_selected(Some(app.actions_sel)),
        );
    }
    let text = app.actions.get(app.actions_sel).map(|a| {
        let mut s = preview_nl(a);
        if !app.trusted {
            s.push_str("\nGoedkeuren is uitgeschakeld: dit dashboard draait niet in een vertrouwde interactieve terminal.\n");
        }
        s
    });
    f.render_widget(
        Paragraph::new(text.unwrap_or_default())
            .wrap(Wrap { trim: false })
            .scroll((app.action_scroll, 0))
            .style(t.text())
            .block(block(
                t,
                if app.trusted {
                    "ACTIEPREVIEW — exact wat wordt uitgevoerd"
                } else {
                    "ACTIEPREVIEW — het privacyprofiel kan inhoud verbergen"
                },
                false,
            )),
        cols[1],
    );
}

fn followups(f: &mut Frame<'_>, app: &App, area: Rect) {
    let t = &app.theme;
    let rows = Layout::vertical([
        Constraint::Percentage(50),
        Constraint::Percentage(50),
        Constraint::Length(1),
    ])
    .split(area);
    let a: Vec<Line> = if app.followups.is_empty() {
        vec![Line::styled(
            "Geen verzonden berichten zonder waargenomen antwoord.",
            t.muted(),
        )]
    } else {
        app.followups
            .iter()
            .map(|x| {
                Line::from(vec![
                    Span::styled(format!("{:>3} d  ", x.days_waiting.unwrap_or(0)), t.warn()),
                    Span::styled(for_terminal_line(&x.to.join(", "), 30), t.muted()),
                    Span::raw("  "),
                    Span::styled(x.subject.clone(), t.text()),
                ])
            })
            .collect()
    };
    f.render_widget(
        Paragraph::new(a).block(block(t, "VERZONDEN ZONDER WAARGENOMEN ANTWOORD", true)),
        rows[0],
    );
    let b: Vec<Line> = if app.unanswered.is_empty() {
        vec![Line::styled(
            "Geen onbeantwoorde berichten waargenomen (laatste 7 dagen).",
            t.muted(),
        )]
    } else {
        app.unanswered
            .iter()
            .map(|m| {
                Line::from(vec![
                    Span::styled(format!("{:<6}", short_date(&m.date)), t.muted()),
                    Span::styled(
                        for_terminal_line(
                            &m.from.as_ref().map(|a| a.email.clone()).unwrap_or_default(),
                            30,
                        ),
                        t.text(),
                    ),
                    Span::raw("  "),
                    Span::styled(m.subject.clone(), t.text()),
                ])
            })
            .collect()
    };
    f.render_widget(
        Paragraph::new(b).block(block(t, "ONTVANGEN, NOG NIET BEANTWOORD", false)),
        rows[1],
    );
    f.render_widget(
        Paragraph::new("Suggesties: een ontbrekend antwoord in MailPilot bewijst niet dat er niet via een ander kanaal is gereageerd.").style(t.muted()),
        rows[2],
    );
}

fn statistics(f: &mut Frame<'_>, app: &App, area: Rect) {
    let t = &app.theme;
    let Some(s) = &app.stats else {
        f.render_widget(
            Paragraph::new("Statistieken laden…")
                .style(t.muted())
                .block(block(t, "STATISTIEKEN", true)),
            area,
        );
        return;
    };
    let max = s
        .days
        .iter()
        .map(|d| d.received.max(d.sent))
        .max()
        .unwrap_or(1)
        .max(1);
    let barw = area.width.saturating_sub(40) as u64;
    let mut lines = vec![Line::from(vec![
        Span::styled("Dag          ", t.muted()),
        Span::styled("ontvangen ", t.accent()),
        Span::styled("verzonden", t.ok()),
    ])];
    for d in &s.days {
        lines.push(Line::from(vec![
            Span::styled(format!("{}   ", d.day), t.muted()),
            Span::styled(
                t.bar().repeat((d.received * barw / max) as usize),
                t.accent(),
            ),
            Span::styled(format!(" {}", d.received), t.text()),
        ]));
        lines.push(Line::from(vec![
            Span::raw("             "),
            Span::styled(t.bar().repeat((d.sent * barw / max) as usize), t.ok()),
            Span::styled(format!(" {}", d.sent), t.text()),
        ]));
    }
    if s.days.is_empty() {
        lines.push(Line::styled(
            "Nog geen gegevens. Druk op S om te synchroniseren.",
            t.muted(),
        ));
    }
    lines.push(Line::raw(""));
    for a in &s.accounts {
        lines.push(Line::styled(
            format!(
                "Account {}: {} berichten, {} ongelezen (lokaal)",
                a.account, a.cached_messages, a.unread_cached
            ),
            t.text(),
        ));
    }
    lines.push(Line::styled(
        format!(
            "Concepten {} · Goedkeuringen {} · Opvolging {}{}",
            s.drafts,
            s.pending_actions,
            s.followups,
            s.busiest_weekday
                .as_ref()
                .map(|d| format!(" · Drukste dag: {d}"))
                .unwrap_or_default()
        ),
        t.text(),
    ));
    lines.push(Line::styled(s.note, t.muted()));
    f.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .block(block(t, "STATISTIEKEN — 14 dagen", true)),
        area,
    );
}

fn security(f: &mut Frame<'_>, app: &App, area: Rect) {
    let t = &app.theme;
    let cfg = app.svc.config();
    let mut lines = vec![
        Line::from(vec![
            Span::styled("Modus          ", t.muted()),
            Span::styled(
                format!(" {} ", cfg.security.mode.label_nl()),
                t.badge(mode_color(cfg.security.mode)),
            ),
            Span::styled(
                format!("  {}", cfg.security.mode.description_nl()),
                t.text(),
            ),
        ]),
        Line::from(vec![
            Span::styled("Privacy        ", t.muted()),
            Span::styled(cfg.privacy.profile.label_nl(), t.text()),
        ]),
    ];
    if let Some(s) = &app.security {
        lines.push(Line::from(vec![
            Span::styled("Wachtwoorden   ", t.muted()),
            Span::styled(
                s.credential_store.clone(),
                if s.credential_store_ok {
                    t.ok()
                } else {
                    t.danger()
                },
            ),
        ]));
        lines.push(Line::from(vec![
            Span::styled("Auditlog       ", t.muted()),
            Span::styled(
                format!(
                    "{} regels, keten {}",
                    s.audit_entries,
                    if s.audit_chain_ok {
                        "intact"
                    } else {
                        "BESCHADIGD"
                    }
                ),
                if s.audit_chain_ok { t.ok() } else { t.danger() },
            ),
        ]));
        lines.push(Line::from(vec![
            Span::styled("Goedkeuringen  ", t.muted()),
            Span::styled(
                format!(
                    "{} wachtend · {} onbekende uitkomst",
                    s.pending_approvals, s.unknown_outcomes
                ),
                t.text(),
            ),
        ]));
        lines.push(Line::raw(""));
        lines.push(Line::styled("Recent geblokkeerd:", t.title()));
        if s.recent_denied.is_empty() {
            lines.push(Line::styled("  (geen)", t.muted()));
        }
        for d in &s.recent_denied {
            lines.push(Line::styled(
                format!("  {}", for_terminal_line(d, 200)),
                t.warn(),
            ));
        }
        lines.push(Line::raw(""));
        lines.push(Line::styled("Beperkingen:", t.title()));
        for l in &s.limitations {
            lines.push(Line::styled(format!("  - {l}"), t.muted()));
        }
    }
    lines.push(Line::raw(""));
    lines.push(Line::styled(
        if app.trusted {
            "M = modus wijzigen · P = privacyprofiel wijzigen (met bevestigingscode)"
        } else {
            "Wijzigen is alleen mogelijk in een vertrouwde interactieve terminal."
        },
        t.accent(),
    ));
    f.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .block(block(t, "SECURITY CENTER", true)),
        area,
    );
}

fn settings(f: &mut Frame<'_>, app: &App, area: Rect) {
    let t = &app.theme;
    let cfg = app.svc.config();
    let p = app.svc.paths();
    let mut lines = vec![
        Line::styled("Locaties", t.title()),
        Line::styled(
            format!("  Configuratie  {}", p.config_file.display()),
            t.text(),
        ),
        Line::styled(format!("  Database      {}", p.db_file.display()), t.text()),
        Line::raw(""),
        Line::styled("Accounts", t.title()),
    ];
    for (id, a) in &cfg.accounts {
        let srv = a
            .imap
            .as_ref()
            .map(|s| format!("IMAP {}:{} ({})", s.host, s.port, s.security.label_nl()))
            .unwrap_or_else(|| a.provider.as_str().into());
        lines.push(Line::styled(
            format!("  {id}  {}  {srv}", a.email),
            t.text(),
        ));
    }
    lines.extend([
        Line::raw(""),
        Line::styled("Synchronisatie", t.title()),
        Line::styled(format!("  interval {} s · max {} gelijktijdige verzoeken · time-out {} s", cfg.sync.interval_seconds, cfg.sync.max_concurrent_requests, cfg.sync.timeout_seconds), t.text()),
        Line::styled("Beveiliging", t.title()),
        Line::styled(format!("  actie verloopt na {} s · goedkeuring geldig {} s · auditlog bewaren {} dagen", cfg.security.pending_action_ttl_seconds, cfg.security.approval_timeout_seconds, cfg.security.audit_retention_days), t.text()),
        Line::styled("Privacy", t.title()),
        Line::styled(format!("  {} · maskeren {} · berichtinhoud lokaal opslaan: nee · externe inhoud: nooit · telemetrie: geen", cfg.privacy.profile.label_nl(), if cfg.privacy.redact_personal_data { "aan" } else { "uit" }), t.text()),
        Line::styled("Weergave", t.title()),
        Line::styled(format!("  thema {} · taal {} · ASCII-modus {}", cfg.application.theme, cfg.application.language, if cfg.application.ascii { "aan" } else { "uit" }), t.text()),
        Line::raw(""),
        Line::styled("Wijzigen: 'mailpilot setup', 'mailpilot accounts …', 'mailpilot security mode …' of config.toml (daarna MailPilot herstarten).", t.muted()),
        Line::styled("AI-koppelingen: 'mailpilot install claude' / 'mailpilot install codex'. Diagnose: 'mailpilot doctor'.", t.muted()),
    ]);
    f.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .block(block(t, "INSTELLINGEN", true)),
        area,
    );
}

fn status_line(f: &mut Frame<'_>, app: &App, area: Rect) {
    let t = &app.theme;
    let Some((msg, level, at)) = &app.status else {
        return;
    };
    if at.elapsed().as_secs() > 12 {
        return;
    }
    let style = match level {
        Level::Info => t.accent(),
        Level::Ok => t.ok(),
        Level::Warn => t.warn(),
        Level::Error => t.danger(),
    };
    f.render_widget(
        Paragraph::new(Line::styled(
            format!(" {}", for_terminal_line(msg, 300)),
            style,
        )),
        area,
    );
}

fn footer(f: &mut Frame<'_>, app: &App, area: Rect, compact: bool) {
    let t = &app.theme;
    let keys: &[(&str, &str)] = match app.screen {
        Screen::Inbox | Screen::Dashboard | Screen::Detail => &[
            ("Enter", "Openen"),
            ("R", "Antwoord"),
            ("F", "Doorsturen"),
            ("A", "Archiveren"),
            ("D", "Prullenbak"),
            ("/", "Zoeken"),
            ("S", "Sync"),
        ],
        Screen::Drafts => &[
            ("Enter", "Bewerken"),
            ("V", "Verzending voorbereiden"),
            ("Del", "Verwijderen"),
            ("N", "Nieuw"),
        ],
        Screen::Approvals => &[
            ("G", "Goedkeuren"),
            ("W", "Afwijzen"),
            ("X", "Annuleren"),
            ("PgUp/PgDn", "Scrollen"),
        ],
        Screen::Security => &[("M", "Modus"), ("P", "Privacy")],
        _ => &[("S", "Sync")],
    };
    let mut spans: Vec<Span> = Vec::new();
    let common: &[(&str, &str)] = if compact {
        &[("?", "Help"), ("Q", "Stop")]
    } else {
        &[
            ("1-8", "Scherm"),
            ("Tab", "Paneel"),
            (":", "Opdrachten"),
            ("?", "Help"),
            ("Q", "Afsluiten"),
        ]
    };
    for (k, d) in common
        .iter()
        .rev()
        .take(2)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .chain(keys.iter())
        .chain(common.iter().take(common.len().saturating_sub(2)))
    {
        spans.push(Span::styled(format!(" {k} "), t.badge(theme::BORDER)));
        spans.push(Span::styled(format!(" {d} "), t.muted()));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width.saturating_sub(2)).max(10);
    let h = h.min(area.height.saturating_sub(2)).max(3);
    Rect {
        x: area.x + (area.width.saturating_sub(w)) / 2,
        y: area.y + (area.height.saturating_sub(h)) / 2,
        width: w,
        height: h,
    }
}

fn field_line<'a>(t: &Theme, label: &str, f: &TextField, focus: bool) -> Line<'a> {
    let mut text = f.lines.first().cloned().unwrap_or_default();
    if focus {
        let b = text
            .char_indices()
            .nth(f.col)
            .map(|(i, _)| i)
            .unwrap_or(text.len());
        text.insert(b, '▏');
    }
    Line::from(vec![
        Span::styled(format!("{label:<11}"), t.muted()),
        Span::styled(text, if focus { t.bold() } else { t.text() }),
    ])
}

fn modal(f: &mut Frame<'_>, app: &App, m: &Modal, area: Rect) {
    let t = &app.theme;
    match m {
        Modal::Help => {
            let r = centered(area, 70, 26);
            f.render_widget(Clear, r);
            let lines: Vec<Line> = [
                ("/", "Zoeken"), ("?", "Help"), ("Tab", "Wisselen tussen navigatie en inhoud"), ("1-8", "Direct naar een scherm"), (":", "Opdrachtpalet (ook Ctrl+P)"),
                ("Enter", "Openen"), ("Esc", "Terug"), ("R / Shift+R", "Antwoord / allen antwoorden voorbereiden"), ("F", "Doorsturen voorbereiden"),
                ("A", "Archiveren voorbereiden"), ("D", "Naar prullenbak voorbereiden"), ("L / U", "Gelezen / ongelezen voorbereiden"), ("N", "Nieuw concept"),
                ("S", "Synchroniseren"), ("Ctrl+F", "Accountfilter wisselen"), ("G / W / X", "Goedkeuren / afwijzen / annuleren (Goedkeuringen)"),
                ("Ctrl+S / Ctrl+V", "Concept opslaan / verzending voorbereiden (editor)"), ("Q", "Afsluiten"),
            ]
            .iter()
            .map(|(k, d)| Line::from(vec![Span::styled(format!(" {k:<16}"), t.accent()), Span::styled(*d, t.text())]))
            .chain([Line::raw(""), Line::styled(" Acties met gevolgen worden altijd eerst voorbereid en pas na uw goedkeuring met code uitgevoerd.", t.muted())])
            .collect();
            f.render_widget(
                Paragraph::new(lines)
                    .wrap(Wrap { trim: false })
                    .block(block(t, "SNELTOETSEN", true)),
                r,
            );
        }
        Modal::Search(fld) => {
            let r = centered(area, 60, 3);
            f.render_widget(Clear, r);
            f.render_widget(
                Paragraph::new(field_line(t, "Zoeken:", fld, true)).block(block(
                    t,
                    "ZOEKEN (Enter)",
                    true,
                )),
                r,
            );
        }
        Modal::Palette { input, sel } => {
            let q = input.text().to_lowercase();
            let items: Vec<_> = App::palette_items()
                .into_iter()
                .filter(|(c, d)| c.contains(&q) || d.to_lowercase().contains(&q))
                .collect();
            let r = centered(area, 50, items.len() as u16 + 4);
            f.render_widget(Clear, r);
            let mut lines = vec![field_line(t, ">", input, true)];
            for (i, (_, d)) in items.iter().enumerate() {
                lines.push(Line::styled(
                    format!(" {d}"),
                    if i == *sel { t.selected() } else { t.text() },
                ));
            }
            f.render_widget(Paragraph::new(lines).block(block(t, "OPDRACHTEN", true)), r);
        }
        Modal::Confirm {
            action_id,
            code,
            input,
            ..
        } => {
            let r = centered(area, 64, 9);
            f.render_widget(Clear, r);
            let kind = app
                .actions
                .iter()
                .find(|a| &a.id == action_id)
                .map(|a| a.kind.label_nl())
                .unwrap_or("Actie");
            let lines = vec![
                Line::styled(
                    format!("U staat op het punt goed te keuren: {kind}"),
                    t.bold(),
                ),
                Line::styled(
                    "De actie wordt direct uitgevoerd zoals in de preview getoond.",
                    t.text(),
                ),
                Line::raw(""),
                Line::from(vec![
                    Span::styled("Typ de code ", t.text()),
                    Span::styled(format!(" {code} "), t.badge(theme::AMBER)),
                    Span::styled(" en druk op Enter (Esc = annuleren)", t.text()),
                ]),
                field_line(t, "Code:", input, true),
            ];
            f.render_widget(Paragraph::new(lines).block(block(t, "GOEDKEUREN", true)), r);
        }
        Modal::ModeChange { mode, code, input } => {
            let r = centered(area, 70, 9);
            f.render_widget(Clear, r);
            let lines = vec![
                Line::from(vec![
                    Span::styled("Nieuwe modus: ", t.text()),
                    Span::styled(format!(" {} ", mode.label_nl()), t.badge(mode_color(*mode))),
                ]),
                Line::styled(mode.description_nl(), t.text()),
                Line::styled("(M = volgende modus kiezen)", t.muted()),
                Line::from(vec![
                    Span::styled("Typ de code ", t.text()),
                    Span::styled(format!(" {code} "), t.badge(theme::AMBER)),
                    Span::styled(" en druk op Enter", t.text()),
                ]),
                field_line(t, "Code:", input, true),
            ];
            f.render_widget(
                Paragraph::new(lines)
                    .wrap(Wrap { trim: false })
                    .block(block(t, "BEVEILIGINGSMODUS", true)),
                r,
            );
        }
        Modal::PrivacyChange {
            profile,
            code,
            input,
        } => {
            let r = centered(area, 70, 8);
            f.render_widget(Clear, r);
            let lines = vec![
                Line::from(vec![
                    Span::styled("Nieuw privacyprofiel: ", t.text()),
                    Span::styled(profile.label_nl(), t.bold()),
                ]),
                Line::raw(""),
                Line::from(vec![
                    Span::styled("Typ de code ", t.text()),
                    Span::styled(format!(" {code} "), t.badge(theme::AMBER)),
                    Span::styled(" en druk op Enter", t.text()),
                ]),
                field_line(t, "Code:", input, true),
            ];
            f.render_widget(Paragraph::new(lines).block(block(t, "PRIVACY", true)), r);
        }
        Modal::Forward { to, .. } => {
            let r = centered(area, 70, 5);
            f.render_widget(Clear, r);
            let lines = vec![
                field_line(t, "Aan:", to, true),
                Line::styled(
                    "Meerdere adressen scheiden met een komma. Enter = concept maken.",
                    t.muted(),
                ),
            ];
            f.render_widget(Paragraph::new(lines).block(block(t, "DOORSTUREN", true)), r);
        }
        Modal::Compose(c) => {
            let r = centered(
                area,
                area.width.saturating_sub(6),
                area.height.saturating_sub(4),
            );
            f.render_widget(Clear, r);
            let b = block(
                t,
                &format!(
                    "CONCEPT — {}  (Tab = veld · Ctrl+S = opslaan · Ctrl+V = verzending voorbereiden · Esc = sluiten)",
                    c.account
                ),
                true,
            );
            let inner = b.inner(r);
            f.render_widget(b, r);
            let rows = Layout::vertical([Constraint::Length(3), Constraint::Min(3)]).split(inner);
            let head = vec![
                field_line(t, "Aan:", &c.to, c.field == 0),
                field_line(t, "CC:", &c.cc, c.field == 1),
                field_line(t, "Onderwerp:", &c.subject, c.field == 2),
            ];
            f.render_widget(Paragraph::new(head), rows[0]);
            let mut body: Vec<Line> = Vec::new();
            for (i, l) in c.body.lines.iter().enumerate() {
                let mut text = l.clone();
                if c.field == 3 && i == c.body.row {
                    let b = text
                        .char_indices()
                        .nth(c.body.col)
                        .map(|(i, _)| i)
                        .unwrap_or(text.len());
                    text.insert(b, '▏');
                }
                body.push(Line::styled(text, t.text()));
            }
            let visible = rows[1].height.saturating_sub(2) as usize;
            let scroll = c.body.row.saturating_sub(visible.saturating_sub(1)) as u16;
            f.render_widget(
                Paragraph::new(body).scroll((scroll, 0)).block(
                    Block::default()
                        .borders(Borders::TOP)
                        .border_style(t.border(c.field == 3))
                        .title(Span::styled(" Tekst ", t.muted())),
                ),
                rows[1],
            );
        }
        Modal::Message { title, body } => {
            let r = centered(area, 76, 14);
            f.render_widget(Clear, r);
            f.render_widget(
                Paragraph::new(
                    for_terminal_line(body, 2000).replace(" Message-ID", "\nMessage-ID"),
                )
                .wrap(Wrap { trim: false })
                .block(block(t, title, true)),
                r,
            );
        }
    }
}
