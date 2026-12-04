//! The object list opened by double-clicking a database: every table in the
//! database, with the metadata a MySQL-family server reports for it.
//!
//! The grid mirrors the data-table styling: the same header band, mono cell
//! font, row height and column separators, so switching tabs does not change
//! the table's visual language.

use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::FocusableExt as _;

use crate::*;


const OBJECT_RIGHT_ALIGNED: [bool; 8] = [false, true, true, false, false, false, false, false];
const OBJECT_MIN_WIDTHS: [f32; 8] = [140., 44., 60., 56., 96., 96., 96., 60.];
/// Cell padding (8px left + 10px right), plus two pixels of shaping slack.
const OBJECT_CELL_SLACK: f32 = 22.;
/// Headers sit a little tighter than data cells; reserve extra room so CJK
/// labels such as "数据长度" are never ellipsized by sub-pixel advances.
const OBJECT_HEADER_SLACK: f32 = 40.;

fn measured_width(
    text: &str,
    font: &gpui_kit::Font,
    size: f32,
    text_system: &gpui_kit::TextSystem,
) -> f32 {
    if text.is_empty() {
        return 0.;
    }
    let font_id = text_system.resolve_font(font);
    text.chars()
        .map(|ch| {
            text_system
                .advance(font_id, px(size), ch)
                .map(|size| f32::from(size.width))
                .unwrap_or(size * 0.6)
        })
        .sum()
}

fn object_header_cell(label: &str, width: f32, right: bool) -> gpui_kit::AnyElement {
    let text = div().truncate().child(label.to_string());
    if width <= 0. {
        return div()
            .flex_1()
            .min_w(px(120.))
            .child(text)
            .into_any_element();
    }
    div()
        .w(px(width))
        .flex_none()
        .pl(px(8.))
        .pr(px(10.))
        .truncate()
        .when(right, |this| this.text_right())
        .child(text)
        .into_any_element()
}

fn object_value_cell(value: &str, width: f32, right: bool, muted: Hsla) -> gpui_kit::AnyElement {
    let empty = value.is_empty();
    let text = if empty {
        "—".to_string()
    } else {
        value.to_string()
    };
    if width <= 0. {
        return div()
            .flex_1()
            .min_w(px(120.))
            .pl(px(8.))
            .pr(px(10.))
            .truncate()
            .when(empty, |this| this.text_color(muted))
            .child(text)
            .into_any_element();
    }
    div()
        .w(px(width))
        .flex_none()
        .pl(px(8.))
        .pr(px(10.))
        .truncate()
        .when(right, |this| this.text_right().font_features(tabular()))
        .when(empty, |this| this.text_color(muted))
        .child(text)
        .into_any_element()
}

impl Omdb {
    pub(crate) fn database_pane(&self, tab: &Tab, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let muted = colors.muted_foreground;
        let fonts = crate::fonts::active(cx);
        let mono = fonts.data_family.clone();
        let data_size = fonts.data_text_size();
        let data_row_height = fonts.data_row_height();
        let state = self.database_objects.get(&tab.key);
        let loaded = state.is_some_and(|state| state.loaded);
        let error = state.and_then(|state| state.error.clone());
        let rows = state.map(|state| state.rows.clone()).unwrap_or_default();
        let connection_id = tab.connection_id.clone();
        let database = tab.database.clone();

        // Measure the actual shaped text instead of estimating character
        // advances: dates, long collation names and CJK comments all need to be
        // visible in full, with horizontal scrolling rather than ellipses.
        let font = gpui_kit::Font {
            family: mono.clone(),
            ..Default::default()
        };
        let text_system = cx.text_system();
        let object_headers = [
            tr("名称"),
            tr("行"),
            tr("数据长度"),
            tr("引擎"),
            tr("创建日期"),
            tr("修改日期"),
            tr("排序规则"),
            tr("注释"),
        ];
        let mut widths = [0f32; 8];
        for (index, header) in object_headers.iter().enumerate() {
            let measured = measured_width(header, &font, data_size, text_system)
                + OBJECT_CELL_SLACK
                + OBJECT_HEADER_SLACK;
            // Fallback shaping can advance CJK fallback glyphs wider than the
            // primary mono font the measure above resolves against. Reserve at
            // least one full em per character so a header never ellipsizes.
            let floor = header.chars().count() as f32 * data_size * 1.25 + OBJECT_CELL_SLACK;
            widths[index] = measured.max(floor);
        }
        for row in &rows {
            let values: [&str; 8] = [
                &row.name,
                &row.rows,
                &row.data_length,
                &row.engine,
                &row.created_at,
                &row.updated_at,
                &row.collation,
                &row.comment,
            ];
            for (index, value) in values.iter().enumerate() {
                let icon = if index == 0 { 16. + 6. } else { 0. };
                widths[index] = widths[index]
                    .max(measured_width(value, &font, data_size, text_system) + OBJECT_CELL_SLACK + icon);
            }
        }
        for index in 0..8 {
            widths[index] = widths[index].max(OBJECT_MIN_WIDTHS[index]);
        }
        let min_width = widths.iter().sum::<f32>();

        let mut list = v_flex()
            .w_full()
            .min_w(px(min_width))
            .h_full()
            .flex_none()
            .font_family(mono)
            .text_size(px(data_size));
        let mut header = h_flex()
            .h(px(data_row_height))
            .flex_none()
            .w_full()
            .items_center()
            .bg(crate::theme::raised())
            .border_b_1()
            .border_color(crate::theme::table_rule());
        for (index, label) in object_headers.iter().enumerate() {
            header = header.child(object_header_cell(
                label,
                widths[index],
                OBJECT_RIGHT_ALIGNED[index],
            ));
        }
        list = list.child(header);

        let body: gpui_kit::AnyElement = if let Some(message) = error {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .p_6()
                .text_color(colors.danger)
                .child(message)
                .into_any_element()
        } else if !loaded {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .text_color(muted)
                .child(
                    Spinner::new()
                        .with_size(gpui_kit::component::Size::Small)
                        .color(muted),
                )
                .child(tr("正在读取表列表…"))
                .into_any_element()
        } else if rows.is_empty() {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_color(muted)
                .child(tr("这个库没有表"))
                .into_any_element()
        } else {
            let mut list_rows = v_flex().flex_1().min_h_0();
            for row in rows {
                let table = row.name.clone();
                let conn = connection_id.clone();
                let db = database.clone();
                let values: [&str; 8] = [
                    &row.name,
                    &row.rows,
                    &row.data_length,
                    &row.engine,
                    &row.created_at,
                    &row.updated_at,
                    &row.collation,
                    &row.comment,
                ];
                // One full-width child, not one child per cell: the native
                // button's content is a centered flex row with its own gap, so
                // handing it loose cells shifts the whole body right relative
                // to the header. The wrapper owns the same fixed cell widths as
                // the header and starts at the left edge.
                let mut content = h_flex()
                    .w_full()
                    .h_full()
                    .items_center()
                    .justify_start()
                    .child(
                        h_flex()
                            .w(px(widths[0]))
                            .flex_none()
                            .items_center()
                            .pl(px(8.))
                            .pr(px(10.))
                            .gap(px(6.))
                            .child(crate::ui::icons::table(false, 16.))
                            .child(div().min_w_0().truncate().child(row.name.clone())),
                    );
                // The header and body consume the same precomputed width for
                // each index. The shared grid cells used to flex to whatever
                // space remained, while the first column had a measured width,
                // so the two rows distributed their columns differently.
                for (index, value) in values.iter().enumerate().skip(1) {
                    content = content.child(object_value_cell(
                        value,
                        widths[index],
                        OBJECT_RIGHT_ALIGNED[index],
                        muted,
                    ));
                }
                let row_element = Button::new(SharedString::from(format!(
                    "object-{}",
                    row.name
                )))
                .custom(gpui_kit::component::button::ButtonCustomVariant::from_colors(
                    gpui_kit::transparent_black(),
                    colors.foreground,
                    cx.theme().sidebar_accent,
                    cx.theme().sidebar_accent,
                ))
                .h(px(data_row_height))
                .min_h(px(data_row_height))
                .flex_none()
                // A table row is navigation, not a form control; right-clicking
                // it must not paint the keyboard focus ring around the row.
                .focus_ring(false)
                .w_full()
                // The shared button adds its own horizontal padding; the header
                // cells are measured from the row's edge, so this row keeps none.
                .px(px(0.))
                .accessibility_label(row.name.clone())
                .child(content)
                .on_click(cx.listener(
                    move |this, event: &gpui_kit::ClickEvent, window, cx| {
                        if event.click_count() >= 2 || event.mouse_position().is_none() {
                            this.open_table(&conn, &db, &table, window, cx);
                        }
                    },
                ));
                list_rows = list_rows.child(row_element);
            }
            div()
                .id("database-objects-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                // Keep the final row clear of the window edge so its lower
                // pixels are never cramped or clipped.
                .pb_4()
                .child(list_rows)
                .into_any_element()
        };
        list = list.child(body);

        div()
            .id("database-objects-scroll")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_x_scroll()
            .bg(crate::theme::grid_surface(cx))
            .child(list)
    }
}
