//! Self-contained "export table" dialog opened from the sidebar context menu.
//!
//! It is scoped explicitly to `(connection_id, database, schema, table)` and
//! never touches the active tab, its filter/order state, or the shared grid.

use crate::*;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::label::Label;

pub(crate) struct ExportTableDialogView {
    main: gpui_kit::WeakEntity<Omdb>,
    connection_name: String,
    connection_id: String,
    database: String,
    schema: String,
    table: String,
    format: ExportFormat,
}

impl ExportTableDialogView {
    pub(crate) fn new(
        main: gpui_kit::WeakEntity<Omdb>,
        connection_name: String,
        connection_id: String,
        database: String,
        schema: String,
        table: String,
    ) -> Self {
        Self {
            main,
            connection_name,
            connection_id,
            database,
            schema,
            table,
            format: ExportFormat::Csv,
        }
    }
}

impl Render for ExportTableDialogView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let muted = colors.muted_foreground;
        let mut formats = v_flex().w_full().gap_1();
        for format in ExportFormat::ALL {
            let selected = self.format == format;
            let weak = cx.entity().downgrade();
            let button = Button::new(SharedString::from(format!(
                "export-table-format-{}",
                format.extension()
            )))
            .small()
            .w_full()
            .justify_start()
            .label(format.label())
            .on_click(move |_, _, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.format = format;
                    cx.notify();
                });
            });
            formats = formats.child(if selected {
                button.primary()
            } else {
                button.outline()
            });
        }

        let export = cx.entity().downgrade();
        let main = self.main.clone();
        let connection_id = self.connection_id.clone();
        let database = self.database.clone();
        let schema = self.schema.clone();
        let table = self.table.clone();
        let footer = h_flex()
            .w_full()
            .justify_end()
            .gap_2()
            .child(
                Button::new("export-table-cancel")
                    .outline()
                    .small()
                    .label(tr("取消"))
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                    }),
            )
            .child(
                Button::new("export-table-confirm")
                    .primary()
                    .small()
                    .label(tr("导出"))
                    .on_click(move |_, window, cx| {
                        let format = export
                            .update(cx, |this, _| this.format)
                            .unwrap_or(ExportFormat::Csv);
                        window.close_dialog(cx);
                        let conn = connection_id.clone();
                        let db = database.clone();
                        let sc = schema.clone();
                        let tb = table.clone();
                        let _ = main.update(cx, |this, cx| {
                            this.start_table_quick_export(&conn, &db, &sc, &tb, format, cx);
                        });
                    }),
            );

        v_flex()
            .w_full()
            .gap_3()
            .child(
                Label::new(trf(
                    "导出「{table}」",
                    &[("table", self.table.clone())],
                ))
                .text_base()
                .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(format!(
                        "{} / {} / {}",
                        self.connection_name, self.database, self.table
                    )),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(tr("选择导出格式")),
            )
            .child(formats)
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(tr("导出将读取该表的全部行，不受当前标签页筛选或排序影响。")),
            )
            .child(div().w_full().h(px(1.)).bg(colors.border))
            .child(footer)
    }
}
