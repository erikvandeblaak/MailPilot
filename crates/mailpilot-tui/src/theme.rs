//! MailPilot visual identity: "midnight" — dark background, calm blue-grey panels,
//! emerald success, amber warnings, red critical, cyan accents. ASCII fallback for
//! terminals without full Unicode; monochrome when colours are disabled.

use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::border;

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub color: bool,
    pub ascii: bool,
}

pub const BG: Color = Color::Rgb(14, 18, 26);
pub const PANEL: Color = Color::Rgb(22, 28, 40);
pub const BORDER: Color = Color::Rgb(54, 66, 88);
pub const BORDER_FOCUS: Color = Color::Rgb(86, 182, 214);
pub const TEXT: Color = Color::Rgb(214, 222, 235);
pub const MUTED: Color = Color::Rgb(120, 134, 158);
pub const ACCENT: Color = Color::Rgb(86, 204, 230);
pub const EMERALD: Color = Color::Rgb(52, 211, 153);
pub const AMBER: Color = Color::Rgb(245, 179, 66);
pub const RED: Color = Color::Rgb(239, 83, 80);
pub const SELECT_BG: Color = Color::Rgb(38, 52, 76);

impl Theme {
    pub fn new(ascii: bool) -> Self {
        let color = std::env::var_os("NO_COLOR").is_none();
        Self { color, ascii }
    }

    fn c(&self, s: Style) -> Style {
        if self.color {
            s
        } else {
            Style::default().add_modifier(s.add_modifier)
        }
    }

    pub fn base(&self) -> Style {
        self.c(Style::default().fg(TEXT).bg(BG))
    }
    pub fn panel(&self) -> Style {
        self.c(Style::default().fg(TEXT).bg(PANEL))
    }
    pub fn border(&self, focus: bool) -> Style {
        self.c(Style::default().fg(if focus { BORDER_FOCUS } else { BORDER }))
    }
    pub fn title(&self) -> Style {
        self.c(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
    }
    pub fn muted(&self) -> Style {
        self.c(Style::default().fg(MUTED))
    }
    pub fn text(&self) -> Style {
        self.c(Style::default().fg(TEXT))
    }
    pub fn bold(&self) -> Style {
        self.c(Style::default().fg(TEXT).add_modifier(Modifier::BOLD))
    }
    pub fn accent(&self) -> Style {
        self.c(Style::default().fg(ACCENT))
    }
    pub fn ok(&self) -> Style {
        self.c(Style::default().fg(EMERALD))
    }
    pub fn warn(&self) -> Style {
        self.c(Style::default().fg(AMBER))
    }
    pub fn danger(&self) -> Style {
        self.c(Style::default().fg(RED).add_modifier(Modifier::BOLD))
    }
    pub fn selected(&self) -> Style {
        if self.color {
            Style::default()
                .bg(SELECT_BG)
                .fg(TEXT)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().add_modifier(Modifier::REVERSED)
        }
    }
    pub fn badge(&self, fg: Color) -> Style {
        if self.color {
            Style::default().fg(BG).bg(fg).add_modifier(Modifier::BOLD)
        } else {
            Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD)
        }
    }

    pub fn border_set(&self) -> border::Set<'static> {
        if self.ascii {
            border::Set {
                top_left: "+",
                top_right: "+",
                bottom_left: "+",
                bottom_right: "+",
                vertical_left: "|",
                vertical_right: "|",
                horizontal_top: "-",
                horizontal_bottom: "-",
            }
        } else {
            border::ROUNDED
        }
    }

    pub fn dot(&self) -> &'static str {
        if self.ascii { "*" } else { "●" }
    }
    pub fn hollow(&self) -> &'static str {
        if self.ascii { "o" } else { "○" }
    }
    pub fn clip(&self) -> &'static str {
        if self.ascii { "@" } else { "⎘" }
    }
    pub fn warn_sym(&self) -> &'static str {
        if self.ascii { "!" } else { "⚠" }
    }
    pub fn bar(&self) -> &'static str {
        if self.ascii { "#" } else { "█" }
    }
    pub fn arrow(&self) -> &'static str {
        if self.ascii { ">" } else { "▸" }
    }
}
