//! Lucide icons served as inline SVG data, matching the reference UI's
//! 24×24 stroke language. The icon set itself is MIT (`icondata_lu`); this
//! module only builds documents and hands them to gpui-component's `Icon`.

use gpui_kit::component::{Icon, Sizable};
use gpui_kit::px;
use gpui_kit::Hsla;
use gpui_kit::Styled;
use gpui_kit::{div, IntoElement, ParentElement};
use icondata_core::IconData;

/// Build an SVG document from one Lucide icon record.
fn svg(data: &IconData) -> Vec<u8> {
    let attr = |name: &str, value: Option<&str>, fallback: &str| {
        format!(" {}=\"{}\"", name, value.unwrap_or(fallback))
    };
    let mut out = String::from("<svg xmlns=\"http://www.w3.org/2000/svg\"");
    out.push_str(&attr("width", data.width, "24"));
    out.push_str(&attr("height", data.height, "24"));
    out.push_str(&attr("viewBox", data.view_box, "0 0 24 24"));
    out.push_str(&attr("fill", data.fill, "none"));
    out.push_str(&attr("stroke", data.stroke, "currentColor"));
    out.push_str(&attr("stroke-width", data.stroke_width, "2"));
    out.push_str(&attr("stroke-linecap", data.stroke_linecap, "round"));
    out.push_str(&attr("stroke-linejoin", data.stroke_linejoin, "round"));
    out.push('>');
    out.push_str(data.data);
    out.push_str("</svg>");
    out.into_bytes()
}

/// A Lucide icon tinted by the caller's text colour.
pub(crate) fn lucide(data: &'static IconData, size: f32) -> Icon {
    Icon::default().data(&svg(data)).with_size(px(size))
}

/// A database engine's own badge: a rounded square with the engine's mark
/// knocked out. Brand colour while the connection is open, grey while closed.
pub(crate) fn engine(engine: &str, size: f32, is_open: bool) -> Option<Icon> {
    let (bytes, brand): (&'static [u8], u32) = match engine.to_ascii_lowercase().as_str() {
        "mysql" | "mariadb" => (include_bytes!("../../assets/icons/mysql.svg"), 0x006694),
        "postgres" | "postgresql" => (
            include_bytes!("../../assets/icons/postgresql.svg"),
            0x4C89FF,
        ),
        "redis" | "valkey" | "keydb" | "dragonfly" => {
            (include_bytes!("../../assets/icons/redis.svg"), 0xE04430)
        }
        "sqlserver" | "sqlserver-legacy" | "mssql" => (
            include_bytes!("../../assets/icons/sqlserver.svg"),
            0x006ADD,
        ),
        _ => return None,
    };
    let tint: Hsla = if is_open {
        gpui_kit::rgb(brand).into()
    } else {
        gpui_kit::rgb(0x8A8A8A).into()
    };
    Some(
        Icon::default()
            .data(bytes)
            .with_size(px(size))
            .text_color(tint),
    )
}

/// The query mark: two colours on one glyph, so it is drawn as two tinted
/// layers — the stacked pages and the magnifier over them.
pub(crate) fn query(is_active: bool, size: f32) -> gpui_kit::AnyElement {
    let ink: Hsla = if is_active {
        gpui_kit::rgb(0x3B74FF).into()
    } else {
        gpui_kit::rgb(0x8A8A8A).into()
    };
    let accent: Hsla = if is_active {
        gpui_kit::rgb(0xFF7900).into()
    } else {
        gpui_kit::rgb(0x8A8A8A).into()
    };
    div()
        .relative()
        .w(px(size))
        .h(px(size))
        .flex_none()
        .child(
            Icon::default()
                .data(include_bytes!("../../assets/icons/query-0.svg"))
                .with_size(px(size))
                .text_color(ink),
        )
        .child(
            div().absolute().inset_0().child(
                Icon::default()
                    .data(include_bytes!("../../assets/icons/query-1.svg"))
                    .with_size(px(size))
                    .text_color(accent),
            ),
        )
        .into_any_element()
}

/// The table mark: brand colour while the table is in front, grey otherwise.
///
/// Lucide, like every icon in the menus: one stroke weight and one grid across
/// the application, so a table looks the same in the tree, in a breadcrumb and
/// in a menu.
pub(crate) fn table(is_active: bool, size: f32) -> Icon {
    let tint: Hsla = if is_active {
        gpui_kit::rgb(0x7487F3).into()
    } else {
        gpui_kit::rgb(0x8A8A8A).into()
    };
    lucide(icondata_lu::LuTable, size).text_color(tint)
}

/// The database mark: brand-blue while the database is expanded, grey while it
/// is collapsed. Lucide, for the same reason as [`table`].
pub(crate) fn database(is_open: bool, size: f32) -> Icon {
    let tint: Hsla = if is_open {
        gpui_kit::rgb(0x409EFF).into()
    } else {
        gpui_kit::rgb(0x8A8A8A).into()
    };
    lucide(icondata_lu::LuDatabase, size).text_color(tint)
}

pub(crate) mod name {
    use super::*;







    pub(crate) fn plus() -> Icon {
        lucide(icondata_lu::LuPlus, 16.)
    }



    pub(crate) fn sort() -> Icon {
        lucide(icondata_lu::LuArrowDownUp, 16.)
    }
    /// A primary-key marker in a header, and the three states of the sort
    /// affordance: sorted up, sorted down, and sortable but unsorted.
    pub(crate) fn key() -> Icon {
        lucide(icondata_lu::LuKey, 16.)
    }
    pub(crate) fn sort_up() -> Icon {
        lucide(icondata_lu::LuArrowUp, 16.)
    }
    pub(crate) fn sort_down() -> Icon {
        lucide(icondata_lu::LuArrowDown, 16.)
    }
    pub(crate) fn sortable() -> Icon {
        lucide(icondata_lu::LuChevronsUpDown, 16.)
    }
    /// A connection: the server a session is open against.
    pub(crate) fn server() -> Icon {
        lucide(icondata_lu::LuServer, 16.)
    }
    /// Import and export: one container, one mirrored arrow, drawn by the same
    /// hand at the same weight. Arrows alone read as "scroll" or "move"; a
    /// container with the arrow going in or out says what it acts on.
    pub(crate) fn data_in() -> Icon {
        lucide(icondata_lu::LuFolderInput, 16.)
    }
    pub(crate) fn data_out() -> Icon {
        lucide(icondata_lu::LuFolderOutput, 16.)
    }
    pub(crate) fn download() -> Icon {
        lucide(icondata_lu::LuDownload, 16.)
    }
    pub(crate) fn upload() -> Icon {
        lucide(icondata_lu::LuUpload, 16.)
    }
}
