//! The reference's own palettes, as data.
//!
//! Every value here is the reference's: the same Oklch lightness or the same
//! hex it ships, carried over unchanged, so a theme picked from this list is
//! that theme rather than an approximation of it. Generated from the palette
//! table — do not hand-edit.

use super::color::{hex, oklch, with_alpha};
use super::{Appearance, Syntax, Theme};
use gpui_kit::Rgba;

/// Hairlines need proportionally more alpha on a light background than on a
/// dark one to read at the same strength.
const HAIRLINE_DARK: f32 = 0.09;
const HAIRLINE_LIGHT: f32 = 0.12;

fn neutral(lightness: f32) -> Rgba {
    oklch(lightness, 0.004, 260.0)
}

fn pure_white() -> Rgba {
    hex(0xFFFFFF)
}

fn pure_black() -> Rgba {
    hex(0x000000)
}

fn t_black() -> Theme {
    Theme {
        name: "Omdb Black".into(),
        appearance: Appearance::Dark,
        is_glass: false,
        opacity: 1.0,
        bg: neutral(0.155),
        panel: neutral(0.148),
        surface: neutral(0.140),
        overlay: neutral(0.200),
        element_hover: with_alpha(pure_white(), 0.05),
        element_active: with_alpha(pure_white(), 0.09),
        control: neutral(0.300),
        border: with_alpha(pure_white(), HAIRLINE_DARK),
        border_strong: with_alpha(pure_white(), 0.16),
        text: neutral(0.93),
        text_muted: neutral(0.76),
        text_faint: neutral(0.62),
        accent: oklch(0.70, 0.15, 250.0),
        on_accent: neutral(0.14),
        selection: with_alpha(oklch(0.68, 0.15, 250.0), 0.28),
        cursor: oklch(0.72, 0.14, 250.0),
        edited: with_alpha(oklch(0.60, 0.15, 75.0), 0.32),
        danger: oklch(0.70, 0.19, 25.0),
        success: oklch(0.72, 0.15, 150.0),
        // The reference has no separate warning tone: its number palette is
        // the warm one, and a warning that reads as a number is the same idea.
        warning: oklch(0.82, 0.12, 75.0),
        syntax: Syntax {
            comment: neutral(0.68),
            keyword: oklch(0.78, 0.13, 300.0),
            string: oklch(0.78, 0.13, 150.0),
            number: oklch(0.82, 0.12, 75.0),
            function: oklch(0.78, 0.12, 250.0),
            ty: oklch(0.80, 0.10, 205.0),
            variable: neutral(0.90),
            operator: neutral(0.74),
        },
    }
}

pub(crate) fn t_dark() -> Theme {
    Theme {
        name: "Omdb Dark".into(),
        appearance: Appearance::Dark,
        is_glass: false,
        opacity: 1.0,
        bg: neutral(0.300),
        panel: neutral(0.260),
        surface: neutral(0.220),
        overlay: neutral(0.350),
        element_hover: with_alpha(pure_white(), 0.05),
        element_active: with_alpha(pure_white(), 0.09),
        control: neutral(0.380),
        border: with_alpha(pure_white(), HAIRLINE_DARK),
        border_strong: with_alpha(pure_white(), 0.16),
        text: neutral(0.93),
        text_muted: neutral(0.76),
        text_faint: neutral(0.62),
        accent: oklch(0.70, 0.15, 250.0),
        on_accent: neutral(0.14),
        selection: with_alpha(oklch(0.68, 0.15, 250.0), 0.28),
        cursor: oklch(0.72, 0.14, 250.0),
        edited: with_alpha(oklch(0.60, 0.15, 75.0), 0.32),
        danger: oklch(0.70, 0.19, 25.0),
        success: oklch(0.72, 0.15, 150.0),
        // The reference has no separate warning tone: its number palette is
        // the warm one, and a warning that reads as a number is the same idea.
        warning: oklch(0.82, 0.12, 75.0),
        syntax: Syntax {
            comment: neutral(0.68),
            keyword: oklch(0.78, 0.13, 300.0),
            string: oklch(0.78, 0.13, 150.0),
            number: oklch(0.82, 0.12, 75.0),
            function: oklch(0.78, 0.12, 250.0),
            ty: oklch(0.80, 0.10, 205.0),
            variable: neutral(0.90),
            operator: neutral(0.74),
        },
    }
}

fn t_gruvbox_dark() -> Theme {
    Theme {
        name: "Gruvbox Dark".into(),
        appearance: Appearance::Dark,
        is_glass: false,
        opacity: 1.0,
        bg: hex(0x32302F),
        panel: hex(0x282828),
        surface: hex(0x1D2021),
        overlay: hex(0x3C3836),
        element_hover: with_alpha(pure_white(), 0.05),
        element_active: with_alpha(pure_white(), 0.09),
        control: hex(0x504945),
        border: with_alpha(pure_white(), HAIRLINE_DARK),
        border_strong: with_alpha(pure_white(), 0.16),
        text: hex(0xFBF1C7),
        text_muted: hex(0xD5C4A1),
        text_faint: hex(0x928374),
        accent: hex(0x83A598),
        on_accent: hex(0x1D2021),
        selection: with_alpha(hex(0x83A598), 0.28),
        cursor: hex(0xEBDBB2),
        edited: with_alpha(hex(0xFABD2F), 0.14),
        danger: hex(0xFF674F),
        success: hex(0xB8BB26),
        // The reference has no separate warning tone: its number palette is
        // the warm one, and a warning that reads as a number is the same idea.
        warning: hex(0xD3869B),
        syntax: Syntax {
            comment: hex(0x9C8D7D),
            keyword: hex(0xFF513B),
            string: hex(0xB8BB26),
            number: hex(0xD3869B),
            function: hex(0xB8BB26),
            ty: hex(0xFABD2F),
            variable: hex(0xEBDBB2),
            operator: hex(0xFE8019),
        },
    }
}

fn t_catppuccin_mocha() -> Theme {
    Theme {
        name: "Catppuccin Mocha".into(),
        appearance: Appearance::Dark,
        is_glass: false,
        opacity: 1.0,
        bg: hex(0x1F1F30),
        panel: hex(0x181825),
        surface: hex(0x10101A),
        overlay: hex(0x313244),
        element_hover: with_alpha(pure_white(), 0.05),
        element_active: with_alpha(pure_white(), 0.09),
        control: hex(0x45475A),
        border: with_alpha(pure_white(), HAIRLINE_DARK),
        border_strong: with_alpha(pure_white(), 0.16),
        text: hex(0xCDD6F4),
        text_muted: hex(0xBAC2DE),
        text_faint: hex(0x9399B2),
        accent: hex(0xB4BEFE),
        on_accent: hex(0x11111B),
        selection: with_alpha(hex(0xB4BEFE), 0.28),
        cursor: hex(0xF5E0DC),
        edited: with_alpha(hex(0xF9E2AF), 0.14),
        danger: hex(0xF38BA8),
        success: hex(0xA6E3A1),
        // The reference has no separate warning tone: its number palette is
        // the warm one, and a warning that reads as a number is the same idea.
        warning: hex(0xFAB387),
        syntax: Syntax {
            comment: hex(0x9399B2),
            keyword: hex(0xCBA6F7),
            string: hex(0xA6E3A1),
            number: hex(0xFAB387),
            function: hex(0x89B4FA),
            ty: hex(0xF9E2AF),
            variable: hex(0xCDD6F4),
            operator: hex(0x89DCEB),
        },
    }
}

fn t_github_dark() -> Theme {
    Theme {
        name: "GitHub Dark".into(),
        appearance: Appearance::Dark,
        is_glass: false,
        opacity: 1.0,
        bg: hex(0x161B22),
        panel: hex(0x0D1117),
        surface: hex(0x010409),
        overlay: hex(0x161B22),
        element_hover: with_alpha(pure_white(), 0.05),
        element_active: with_alpha(pure_white(), 0.09),
        control: hex(0x21262D),
        border: with_alpha(pure_white(), HAIRLINE_DARK),
        border_strong: with_alpha(pure_white(), 0.16),
        text: hex(0xE6EDF3),
        text_muted: hex(0x9198A1),
        text_faint: hex(0x6E7681),
        accent: hex(0x4493F8),
        on_accent: pure_white(),
        selection: with_alpha(hex(0x4493F8), 0.28),
        cursor: hex(0x4493F8),
        edited: with_alpha(hex(0xD29922), 0.14),
        danger: hex(0xFA534B),
        success: hex(0x3FB950),
        // The reference has no separate warning tone: its number palette is
        // the warm one, and a warning that reads as a number is the same idea.
        warning: hex(0x79C0FF),
        syntax: Syntax {
            comment: hex(0x8B949E),
            keyword: hex(0xFF7B72),
            string: hex(0xA5D6FF),
            number: hex(0x79C0FF),
            function: hex(0xD2A8FF),
            ty: hex(0xFFA657),
            variable: hex(0xE6EDF3),
            operator: hex(0xFF7B72),
        },
    }
}

fn t_tokyo_night() -> Theme {
    Theme {
        name: "Tokyo Night".into(),
        appearance: Appearance::Dark,
        is_glass: false,
        opacity: 1.0,
        bg: hex(0x1F2335),
        panel: hex(0x1A1B26),
        surface: hex(0x0C0E14),
        overlay: hex(0x292E42),
        element_hover: with_alpha(pure_white(), 0.05),
        element_active: with_alpha(pure_white(), 0.09),
        control: hex(0x3B4261),
        border: with_alpha(pure_white(), HAIRLINE_DARK),
        border_strong: with_alpha(pure_white(), 0.16),
        text: hex(0xC7D2FD),
        text_muted: hex(0xA9B1D6),
        text_faint: hex(0x737AA2),
        accent: hex(0x7AA2F7),
        on_accent: hex(0x1A1B26),
        selection: with_alpha(hex(0x7AA2F7), 0.28),
        cursor: hex(0xC0CAF5),
        edited: with_alpha(hex(0xE0AF68), 0.14),
        danger: hex(0xF7768E),
        success: hex(0x9ECE6A),
        // The reference has no separate warning tone: its number palette is
        // the warm one, and a warning that reads as a number is the same idea.
        warning: hex(0xFF9E64),
        syntax: Syntax {
            comment: hex(0x7882AE),
            keyword: hex(0xBB9AF7),
            string: hex(0x9ECE6A),
            number: hex(0xFF9E64),
            function: hex(0x7AA2F7),
            ty: hex(0x2AC3DE),
            variable: hex(0xC0CAF5),
            operator: hex(0x89DDFF),
        },
    }
}

fn t_dracula() -> Theme {
    Theme {
        name: "Dracula".into(),
        appearance: Appearance::Dark,
        is_glass: false,
        opacity: 1.0,
        bg: hex(0x343746),
        panel: hex(0x282A36),
        surface: hex(0x1F202A),
        overlay: hex(0x343746),
        element_hover: with_alpha(pure_white(), 0.05),
        element_active: with_alpha(pure_white(), 0.09),
        control: hex(0x44475A),
        border: with_alpha(pure_white(), HAIRLINE_DARK),
        border_strong: with_alpha(pure_white(), 0.16),
        text: hex(0xF8F8F2),
        text_muted: hex(0x8EA0D5),
        text_faint: hex(0x7F91C5),
        accent: hex(0xBD93F9),
        on_accent: hex(0x282A36),
        selection: with_alpha(hex(0xBD93F9), 0.28),
        cursor: hex(0xF8F8F2),
        edited: with_alpha(hex(0xF1FA8C), 0.14),
        danger: hex(0xFF7773),
        success: hex(0x50FA7B),
        // The reference has no separate warning tone: its number palette is
        // the warm one, and a warning that reads as a number is the same idea.
        warning: hex(0xBD93F9),
        syntax: Syntax {
            comment: hex(0x7F91C5),
            keyword: hex(0xFF79C6),
            string: hex(0xF1FA8C),
            number: hex(0xBD93F9),
            function: hex(0x50FA7B),
            ty: hex(0x8BE9FD),
            variable: hex(0xF8F8F2),
            operator: hex(0xFF79C6),
        },
    }
}

fn t_one_dark() -> Theme {
    Theme {
        name: "One Dark".into(),
        appearance: Appearance::Dark,
        is_glass: false,
        opacity: 1.0,
        bg: hex(0x282C34),
        panel: hex(0x20242A),
        surface: hex(0x181A1F),
        overlay: hex(0x2C313A),
        element_hover: with_alpha(pure_white(), 0.05),
        element_active: with_alpha(pure_white(), 0.09),
        control: hex(0x3E4451),
        border: with_alpha(pure_white(), HAIRLINE_DARK),
        border_strong: with_alpha(pure_white(), 0.16),
        text: hex(0xD7DAE0),
        text_muted: hex(0xABB2BF),
        text_faint: hex(0x7F848E),
        accent: hex(0x61AFEF),
        on_accent: hex(0x282C34),
        selection: with_alpha(hex(0x61AFEF), 0.28),
        cursor: hex(0x528BFF),
        edited: with_alpha(hex(0xE5C07B), 0.14),
        danger: hex(0xE46F78),
        success: hex(0x98C379),
        // The reference has no separate warning tone: its number palette is
        // the warm one, and a warning that reads as a number is the same idea.
        warning: hex(0xD19A66),
        syntax: Syntax {
            comment: hex(0x868B95),
            keyword: hex(0xC678DD),
            string: hex(0x98C379),
            number: hex(0xD19A66),
            function: hex(0x61AFEF),
            ty: hex(0xE5C07B),
            variable: hex(0xABB2BF),
            operator: hex(0x56B6C2),
        },
    }
}

pub(crate) fn t_light() -> Theme {
    Theme {
        name: "Omdb Light".into(),
        appearance: Appearance::Light,
        is_glass: false,
        opacity: 1.0,
        bg: pure_white(),
        panel: neutral(0.972),
        surface: neutral(0.940),
        overlay: pure_white(),
        element_hover: with_alpha(pure_black(), 0.04),
        element_active: with_alpha(pure_black(), 0.08),
        control: neutral(0.920),
        border: with_alpha(pure_black(), HAIRLINE_LIGHT),
        border_strong: with_alpha(pure_black(), 0.20),
        text: neutral(0.26),
        text_muted: neutral(0.45),
        text_faint: neutral(0.58),
        accent: oklch(0.52, 0.17, 250.0),
        on_accent: pure_white(),
        selection: with_alpha(oklch(0.52, 0.17, 250.0), 0.20),
        cursor: oklch(0.48, 0.18, 250.0),
        edited: with_alpha(oklch(0.80, 0.14, 75.0), 0.30),
        danger: oklch(0.52, 0.20, 25.0),
        success: oklch(0.52, 0.15, 150.0),
        // The reference has no separate warning tone: its number palette is
        // the warm one, and a warning that reads as a number is the same idea.
        warning: oklch(0.48, 0.15, 65.0),
        syntax: Syntax {
            comment: neutral(0.46),
            keyword: oklch(0.48, 0.16, 300.0),
            string: oklch(0.44, 0.14, 150.0),
            number: oklch(0.48, 0.15, 65.0),
            function: oklch(0.46, 0.16, 250.0),
            ty: oklch(0.44, 0.12, 205.0),
            variable: neutral(0.28),
            operator: neutral(0.40),
        },
    }
}

fn t_gruvbox_light() -> Theme {
    Theme {
        name: "Gruvbox Light".into(),
        appearance: Appearance::Light,
        is_glass: false,
        opacity: 1.0,
        bg: hex(0xFBF1C7),
        panel: hex(0xF2E5BC),
        surface: hex(0xEBDBB2),
        overlay: hex(0xF9F5D7),
        element_hover: with_alpha(pure_black(), 0.04),
        element_active: with_alpha(pure_black(), 0.08),
        control: hex(0xD5C4A1),
        border: with_alpha(pure_black(), HAIRLINE_LIGHT),
        border_strong: with_alpha(pure_black(), 0.20),
        text: hex(0x282828),
        text_muted: hex(0x504945),
        text_faint: hex(0x928374),
        accent: hex(0x076678),
        on_accent: hex(0xF9F5D7),
        selection: with_alpha(hex(0x076678), 0.28),
        cursor: hex(0x3C3836),
        edited: with_alpha(hex(0xB57614), 0.14),
        danger: hex(0x9D0006),
        success: hex(0x79740E),
        // The reference has no separate warning tone: its number palette is
        // the warm one, and a warning that reads as a number is the same idea.
        warning: hex(0x8F3F71),
        syntax: Syntax {
            comment: hex(0x726456),
            keyword: hex(0x9D0006),
            string: hex(0x6F6900),
            number: hex(0x8F3F71),
            function: hex(0x6F6900),
            ty: hex(0x955800),
            variable: hex(0x3C3836),
            operator: hex(0xAF3A03),
        },
    }
}

fn t_catppuccin_latte() -> Theme {
    Theme {
        name: "Catppuccin Latte".into(),
        appearance: Appearance::Light,
        is_glass: false,
        opacity: 1.0,
        bg: hex(0xF0F2F6),
        panel: hex(0xE6E9EF),
        surface: hex(0xDCE0E8),
        overlay: hex(0xF0F2F6),
        element_hover: with_alpha(pure_black(), 0.04),
        element_active: with_alpha(pure_black(), 0.08),
        control: hex(0xBCC0CC),
        border: with_alpha(pure_black(), HAIRLINE_LIGHT),
        border_strong: with_alpha(pure_black(), 0.20),
        text: hex(0x34364F),
        text_muted: hex(0x5C5F77),
        text_faint: hex(0x7C7F93),
        accent: hex(0x6174E8),
        on_accent: hex(0xDCE0E8),
        selection: with_alpha(hex(0x7287FD), 0.28),
        cursor: hex(0xDC8A78),
        edited: with_alpha(hex(0xDF8E1D), 0.14),
        danger: hex(0xD10D38),
        success: hex(0x319218),
        // The reference has no separate warning tone: its number palette is
        // the warm one, and a warning that reads as a number is the same idea.
        warning: hex(0xC72D00),
        syntax: Syntax {
            comment: hex(0x65687C),
            keyword: hex(0x8738EE),
            string: hex(0x0E7A00),
            number: hex(0xC72D00),
            function: hex(0x155DEC),
            ty: hex(0xA15500),
            variable: hex(0x4C4F69),
            operator: hex(0x006EAB),
        },
    }
}

fn t_github_light() -> Theme {
    Theme {
        name: "GitHub Light".into(),
        appearance: Appearance::Light,
        is_glass: false,
        opacity: 1.0,
        bg: pure_white(),
        panel: hex(0xF4F6F8),
        surface: hex(0xE6EAEF),
        overlay: pure_white(),
        element_hover: with_alpha(pure_black(), 0.04),
        element_active: with_alpha(pure_black(), 0.08),
        control: hex(0xF6F8FA),
        border: with_alpha(pure_black(), HAIRLINE_LIGHT),
        border_strong: with_alpha(pure_black(), 0.20),
        text: hex(0x1F2328),
        text_muted: hex(0x59636E),
        text_faint: hex(0x818B98),
        accent: hex(0x0969DA),
        on_accent: pure_white(),
        selection: with_alpha(hex(0x0969DA), 0.28),
        cursor: hex(0x0969DA),
        edited: with_alpha(hex(0x9A6700), 0.14),
        danger: hex(0xD1242F),
        success: hex(0x1A7F37),
        // The reference has no separate warning tone: its number palette is
        // the warm one, and a warning that reads as a number is the same idea.
        warning: hex(0x0550AE),
        syntax: Syntax {
            comment: hex(0x59636E),
            keyword: hex(0xCF222E),
            string: hex(0x0A3069),
            number: hex(0x0550AE),
            function: hex(0x6639BA),
            ty: hex(0x953800),
            variable: hex(0x1F2328),
            operator: hex(0xCF222E),
        },
    }
}

fn t_tokyo_night_day() -> Theme {
    Theme {
        name: "Tokyo Night Day".into(),
        appearance: Appearance::Light,
        is_glass: false,
        opacity: 1.0,
        bg: hex(0xE1E2E7),
        panel: hex(0xD0D5E3),
        surface: hex(0xC1C9DF),
        overlay: hex(0xE1E2E7),
        element_hover: with_alpha(pure_black(), 0.04),
        element_active: with_alpha(pure_black(), 0.08),
        control: hex(0xA8AECB),
        border: with_alpha(pure_black(), HAIRLINE_LIGHT),
        border_strong: with_alpha(pure_black(), 0.20),
        text: hex(0x031F7B),
        text_muted: hex(0x42518C),
        text_faint: hex(0x68709A),
        accent: hex(0x2272DD),
        on_accent: hex(0xE1E2E7),
        selection: with_alpha(hex(0x2E7DE9), 0.28),
        cursor: hex(0x3760BF),
        edited: with_alpha(hex(0x8C6C3E), 0.14),
        danger: hex(0xBB003A),
        success: hex(0x587539),
        // The reference has no separate warning tone: its number palette is
        // the warm one, and a warning that reads as a number is the same idea.
        warning: hex(0x974500),
        syntax: Syntax {
            comment: hex(0x535A80),
            keyword: hex(0x7B30CE),
            string: hex(0x496529),
            number: hex(0x974500),
            function: hex(0x0058C1),
            ty: hex(0x006678),
            variable: hex(0x2F57B6),
            operator: hex(0x00657E),
        },
    }
}

fn t_dracula_light() -> Theme {
    Theme {
        name: "Dracula Light".into(),
        appearance: Appearance::Light,
        is_glass: false,
        opacity: 1.0,
        bg: hex(0xFFFBEB),
        panel: hex(0xECE9DF),
        surface: hex(0xDEDCCF),
        overlay: hex(0xFFFBEB),
        element_hover: with_alpha(pure_black(), 0.04),
        element_active: with_alpha(pure_black(), 0.08),
        control: hex(0xCFCFDE),
        border: with_alpha(pure_black(), HAIRLINE_LIGHT),
        border_strong: with_alpha(pure_black(), 0.20),
        text: hex(0x1F1F1F),
        text_muted: hex(0x676147),
        text_faint: hex(0x6C664B),
        accent: hex(0x644AC9),
        on_accent: hex(0xFFFBEB),
        selection: with_alpha(hex(0x644AC9), 0.28),
        cursor: hex(0x1F1F1F),
        edited: with_alpha(hex(0x846E15), 0.14),
        danger: hex(0xC33223),
        success: hex(0x14710A),
        // The reference has no separate warning tone: its number palette is
        // the warm one, and a warning that reads as a number is the same idea.
        warning: hex(0x644AC9),
        syntax: Syntax {
            comment: hex(0x6C664B),
            keyword: hex(0xA3144D),
            string: hex(0x7D6707),
            number: hex(0x644AC9),
            function: hex(0x14710A),
            ty: hex(0x036A96),
            variable: hex(0x1F1F1F),
            operator: hex(0xA3144D),
        },
    }
}

fn t_one_light() -> Theme {
    Theme {
        name: "One Light".into(),
        appearance: Appearance::Light,
        is_glass: false,
        opacity: 1.0,
        bg: hex(0xFAFAFA),
        panel: hex(0xEAEAEB),
        surface: hex(0xDBDBDC),
        overlay: hex(0xFAFAFA),
        element_hover: with_alpha(pure_black(), 0.04),
        element_active: with_alpha(pure_black(), 0.08),
        control: hex(0xE5E5E6),
        border: with_alpha(pure_black(), HAIRLINE_LIGHT),
        border_strong: with_alpha(pure_black(), 0.20),
        text: hex(0x33353D),
        text_muted: hex(0x5D606B),
        text_faint: hex(0x909197),
        accent: hex(0x4078F2),
        on_accent: hex(0xFAFAFA),
        selection: with_alpha(hex(0x4078F2), 0.28),
        cursor: hex(0x526FFF),
        edited: with_alpha(hex(0xC18401), 0.14),
        danger: hex(0xC2352C),
        success: hex(0x3B8C3B),
        // The reference has no separate warning tone: its number palette is
        // the warm one, and a warning that reads as a number is the same idea.
        warning: hex(0x906000),
        syntax: Syntax {
            comment: hex(0x68696F),
            keyword: hex(0xA626A4),
            string: hex(0x257927),
            number: hex(0x906000),
            function: hex(0x2D62DA),
            ty: hex(0x975D00),
            variable: hex(0x383A42),
            operator: hex(0x0070A7),
        },
    }
}

/// Every palette the picker lists, in the reference's own order: the opaque
/// ones first, then the glass variant of each that has one.
pub(crate) fn themes() -> Vec<Theme> {
    vec![
        t_black(),
        t_dark(),
        t_dark().glassed(),
        t_gruvbox_dark(),
        t_gruvbox_dark().glassed(),
        t_catppuccin_mocha(),
        t_catppuccin_mocha().glassed(),
        t_github_dark(),
        t_github_dark().glassed(),
        t_tokyo_night(),
        t_tokyo_night().glassed(),
        t_dracula(),
        t_dracula().glassed(),
        t_one_dark(),
        t_one_dark().glassed(),
        t_light(),
        t_light().glassed(),
        t_gruvbox_light(),
        t_gruvbox_light().glassed(),
        t_catppuccin_latte(),
        t_catppuccin_latte().glassed(),
        t_github_light(),
        t_github_light().glassed(),
        t_tokyo_night_day(),
        t_tokyo_night_day().glassed(),
        t_dracula_light(),
        t_dracula_light().glassed(),
        t_one_light(),
        t_one_light().glassed(),
    ]
}
