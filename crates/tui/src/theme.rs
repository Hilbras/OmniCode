//! Terminal palette mirroring the OmniCode studio-gold look.

use ratatui::style::{Color, Modifier, Style};

/// Semantic color tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub primary: Color,
    pub accent: Color,
    pub text: Color,
    pub text_strong: Color,
    pub text_dim: Color,
    pub text_muted: Color,
    pub border: Color,
    pub border_focus: Color,
    pub success: Color,
    pub warning: Color,
    pub error: Color,
    pub shell_mode: Color,
    /// User-message role colour (old `roleUser` token), distinct from primary.
    pub role_user: Color,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            primary: rgb(0xF9, 0xD0, 0x6A),
            accent: rgb(0xE8, 0xA8, 0x57),
            text: rgb(0xE0, 0xE0, 0xE0),
            text_strong: rgb(0xF5, 0xF5, 0xF5),
            text_dim: rgb(0x88, 0x88, 0x88),
            text_muted: rgb(0x6B, 0x6B, 0x6B),
            border: rgb(0xB8, 0x93, 0x4E),
            border_focus: rgb(0xF9, 0x73, 0x16),
            success: rgb(0x4E, 0xC8, 0x7E),
            warning: rgb(0xF9, 0x73, 0x16),
            error: rgb(0xE8, 0x54, 0x54),
            shell_mode: rgb(0xBD, 0x93, 0xF9),
            role_user: rgb(0xFF, 0xA5, 0x3D),
        }
    }

    pub fn light() -> Self {
        Self {
            primary: rgb(0xA1, 0x62, 0x07),
            accent: rgb(0xB4, 0x53, 0x09),
            text: rgb(0x1A, 0x1A, 0x1A),
            text_strong: rgb(0x1A, 0x1A, 0x1A),
            text_dim: rgb(0x45, 0x45, 0x45),
            text_muted: rgb(0x5F, 0x5F, 0x5F),
            border: rgb(0xA0, 0x7E, 0x33),
            border_focus: rgb(0xA8, 0x3A, 0x0B),
            success: rgb(0x0E, 0x7A, 0x38),
            warning: rgb(0xA8, 0x3A, 0x0B),
            error: rgb(0xB9, 0x1C, 0x1C),
            shell_mode: rgb(0x7C, 0x3A, 0xED),
            role_user: rgb(0x7C, 0x2D, 0x12),
        }
    }

    pub fn fg(&self, color: Color) -> Style {
        Style::default().fg(color)
    }

    pub fn bold(&self, color: Color) -> Style {
        Style::default().fg(color).add_modifier(Modifier::BOLD)
    }

    pub fn dim(&self, color: Color) -> Style {
        Style::default().fg(color).add_modifier(Modifier::DIM)
    }

    pub fn italic(&self, color: Color) -> Style {
        Style::default().fg(color).add_modifier(Modifier::ITALIC)
    }
}

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::Rgb(r, g, b)
}
