use super::*;

/// Display width of a string in character cells: CJK glyphs count as two.
fn text_units(text: &str) -> usize {
    text.chars()
        .map(|ch| if (ch as u32) >= 0x2E80 { 2 } else { 1 })
        .sum()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct GridSelection {
    pub(crate) anchor: Option<usize>,
    pub(crate) focus: Option<usize>,
    /// Additional rows pinned via Cmd/Ctrl+Click before the active range.
    pub(crate) extra_rows: std::collections::BTreeSet<usize>,
    pub(crate) dragging: bool,
    /// Prevents the immediate `TableEvent::SelectCell`/`SelectRow` emitted
    /// after a pointer press from clobbering Shift/Cmd/drag selection.
    pub(crate) suppress_table_sync: bool,
}

impl GridSelection {
    pub(crate) fn begin_row(
        &mut self,
        row: usize,
        shift: bool,
        toggle: bool,
        fallback_selected: usize,
    ) {
        self.suppress_table_sync = true;
        if shift {
            if self.anchor.is_none() {
                self.anchor = Some(fallback_selected);
            }
            self.focus = Some(row);
            self.dragging = true;
            return;
        }
        if toggle {
            if let Some((start, end)) = self.active_range() {
                self.extra_rows.extend(start..=end);
            } else {
                self.extra_rows.insert(fallback_selected);
            }
            if !self.extra_rows.remove(&row) {
                self.extra_rows.insert(row);
                self.anchor = Some(row);
                self.focus = Some(row);
            } else {
                let next = self.extra_rows.iter().next_back().copied();
                self.anchor = next;
                self.focus = next;
            }
            self.dragging = false;
            return;
        }
        self.extra_rows.clear();
        self.anchor = Some(row);
        self.focus = Some(row);
        self.dragging = true;
    }

    pub(crate) fn select_single(&mut self, row: usize) {
        self.extra_rows.clear();
        self.anchor = Some(row);
        self.focus = Some(row);
        self.dragging = false;
        self.suppress_table_sync = false;
    }

    pub(crate) fn extend_to(&mut self, row: usize) -> bool {
        if !self.dragging || self.focus == Some(row) {
            return false;
        }
        self.focus = Some(row);
        // Once a drag moves to a different row, the starting cell's click
        // event won't fire, so clear the click-sync suppression now.
        self.suppress_table_sync = false;
        true
    }

    pub(crate) fn finish_drag(&mut self) -> bool {
        if self.dragging {
            self.dragging = false;
            true
        } else {
            false
        }
    }

    pub(crate) fn clear(&mut self) {
        self.anchor = None;
        self.focus = None;
        self.extra_rows.clear();
        self.dragging = false;
        self.suppress_table_sync = false;
    }

    fn active_range(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        let focus = self.focus.unwrap_or(anchor);
        Some((anchor.min(focus), anchor.max(focus)))
    }

    pub(crate) fn has_selection(&self, max_rows: usize) -> bool {
        max_rows > 0
            && (self.anchor.is_some() || self.extra_rows.iter().any(|&row| row < max_rows))
    }

    pub(crate) fn contains_row(&self, row: usize, max_rows: usize) -> bool {
        if row >= max_rows {
            return false;
        }
        if self.extra_rows.contains(&row) {
            return true;
        }
        self.active_range().is_some_and(|(start, end)| {
            let start = start.min(max_rows - 1);
            let end = end.min(max_rows - 1);
            row >= start && row <= end
        })
    }

    pub(crate) fn selected_rows(&self, max_rows: usize) -> Vec<usize> {
        if max_rows == 0 {
            return Vec::new();
        }
        let mut rows = std::collections::BTreeSet::new();
        for &row in &self.extra_rows {
            if row < max_rows {
                rows.insert(row);
            }
        }
        if let Some((start, end)) = self.active_range() {
            let start = start.min(max_rows - 1);
            let end = end.min(max_rows - 1);
            rows.extend(start..=end);
        }
        rows.into_iter().collect()
    }

    pub(crate) fn is_multi_row(&self, max_rows: usize) -> bool {
        self.selected_rows(max_rows).len() > 1
    }

    pub(crate) fn effective_rows(&self, fallback_row: usize, max_rows: usize) -> Vec<usize> {
        let rows = self.selected_rows(max_rows);
        if !rows.is_empty() {
            rows
        } else if fallback_row < max_rows {
            vec![fallback_row]
        } else {
            Vec::new()
        }
    }
}

#[derive(Clone)]
pub(crate) struct GridDelegate {
    pub(crate) columns: Vec<String>,
    pub(crate) rows: Vec<Vec<CellValue>>,
    pub(crate) meta: Vec<ColumnMeta>,
    pub(crate) show_comments: bool,
    pub(crate) show_types: bool,
    pub(crate) stripe: bool,
    pub(crate) zoom: f32,
    pub(crate) null_display_text: String,
    /// Data-column indexes hidden from the grid.
    pub(crate) hidden: HashSet<usize>,
    /// User-set column widths, normalized to 100% zoom. Shared with the
    /// table event subscriber so resize events can be recorded without
    /// re-entering the table entity.
    pub(crate) widths: Rc<RefCell<HashMap<usize, f32>>>,
    /// Width of the table viewport, measured from layout. Shared so the last
    /// column can absorb the remaining space instead of leaving a blank strip.
    pub(crate) viewport: Rc<Cell<f32>>,
    /// Data-column indexes in display order. Freezing moves a column into
    /// the pinned block at the front of this list; the table's fixed pane
    /// draws the block, so it does not scroll sideways.
    pub(crate) order: Vec<usize>,
    /// Number of visible data columns frozen from the left.
    pub(crate) frozen: usize,
    pub(crate) row_offset: usize,
    /// The row the user last selected, so the grid can wash it like the
    /// reference's grid does.
    pub(crate) selected: usize,
    /// Cell/row drag and Shift+click range selection.
    pub(crate) selection: GridSelection,
    pub(crate) editing: Option<EditingCell>,
    /// Data cells whose value differs from the database.
    pub(crate) dirty: HashSet<(usize, usize)>,
    /// Appended rows that are not in the database yet.
    pub(crate) new_rows: HashSet<usize>,
    /// Existing rows marked for deletion.
    pub(crate) deleted_rows: HashSet<usize>,
    /// Present for grids that expose context menus. `editable` decides whether
    /// the edit actions are enabled.
    pub(crate) weak: Option<gpui_kit::WeakEntity<Omdb>>,
    /// The owning app, so header actions can open dialogs and update settings.
    pub(crate) app: gpui_kit::WeakEntity<Omdb>,
    pub(crate) connection: Option<Connection>,
    pub(crate) table_name: Option<String>,
    /// Whether cells/rows can be edited in place.
    pub(crate) editable: bool,
    /// The columns the grid is ordered by, in order, with the direction: data
    /// column index and ascending flag. The header draws its arrows from this,
    /// so a sort that changed the SQL says so in the column it changed.
    pub(crate) sort_keys: Vec<(usize, bool)>,
    /// Fit widths computed from the header and first rows, per data column.
    /// `base_width` scans up to 200 cell values, and layout asks for every
    /// column on every frame; `content_width` asks again once per visible row.
    /// Repeating that scan for each call is what made scrolling CPU-bound, so
    /// each column's fit is worked out once. A fresh delegate is built for
    /// every load; edits made in place clear the cache.
    pub(crate) fit_widths: RefCell<HashMap<usize, f32>>,
}

impl GridDelegate {
    pub(crate) fn visible_len(&self) -> usize {
        self.order
            .iter()
            .filter(|data| **data < self.columns.len() && !self.hidden.contains(*data))
            .count()
    }

    /// Map a rendered column index (1-based, after the row-number column) to
    /// its data column.
    pub(crate) fn view_to_data(&self, view: usize) -> Option<usize> {
        if view == 0 {
            return None;
        }
        self.order
            .iter()
            .copied()
            .filter(|data| *data < self.columns.len() && !self.hidden.contains(data))
            .nth(view - 1)
    }

    /// Map a data column to its rendered column index (1-based).
    pub(crate) fn data_to_view(&self, data: usize) -> Option<usize> {
        if data >= self.columns.len() || self.hidden.contains(&data) {
            return None;
        }
        self.order
            .iter()
            .filter(|index| **index < self.columns.len() && !self.hidden.contains(*index))
            .position(|index| *index == data)
            .map(|position| position + 1)
    }

    /// The data columns currently pinned at the left edge, in display order.
    pub(crate) fn frozen_visible(&self) -> Vec<usize> {
        self.order
            .iter()
            .copied()
            .filter(|data| *data < self.columns.len() && !self.hidden.contains(data))
            .take(self.frozen)
            .collect()
    }

    /// Whether one column is part of the pinned block.
    pub(crate) fn is_frozen(&self, data: usize) -> bool {
        self.frozen > 0 && self.frozen_visible().contains(&data)
    }

    /// Put a column at the front of the table, in the pinned block. Pinned
    /// columns keep the table's column order among themselves; the block is
    /// what does not move when the grid scrolls sideways.
    pub(crate) fn freeze_column(&mut self, data: usize) {
        if data >= self.columns.len() || self.hidden.contains(&data) {
            return;
        }
        let mut pinned = self.frozen_visible();
        if pinned.contains(&data) {
            return;
        }
        pinned.push(data);
        self.set_frozen(pinned);
    }

    /// Take one column out of the pinned block and return it to its natural
    /// place in the row.
    pub(crate) fn unfreeze_column(&mut self, data: usize) {
        let mut pinned = self.frozen_visible();
        if !pinned.contains(&data) {
            return;
        }
        pinned.retain(|index| *index != data);
        self.set_frozen(pinned);
    }

    /// Release every pinned column, restoring the table's natural order.
    pub(crate) fn unfreeze_all(&mut self) {
        self.frozen = 0;
        self.order = (0..self.columns.len()).collect();
    }

    pub(crate) fn set_frozen(&mut self, mut pinned: Vec<usize>) {
        pinned.retain(|data| *data < self.columns.len() && !self.hidden.contains(data));
        pinned.sort_unstable();
        pinned.dedup();
        let frozen = pinned.len();
        let keep: HashSet<usize> = pinned.iter().copied().collect();
        let mut order = pinned;
        order.extend((0..self.columns.len()).filter(|data| !keep.contains(data)));
        self.order = order;
        self.frozen = frozen;
    }

    pub(crate) fn has_primary_key(&self) -> bool {
        self.meta.iter().any(|meta| meta.is_primary_key)
    }

    pub(crate) fn base_width(&self, data: usize) -> f32 {
        if let Some(width) = self.fit_widths.borrow().get(&data).copied() {
            return width;
        }
        let width = self.compute_base_width(data);
        self.fit_widths.borrow_mut().insert(data, width);
        width
    }

    /// Figure out one column's natural width from its header and first rows.
    /// Callers go through [`Self::base_width`], which caches this per column.
    fn compute_base_width(&self, data: usize) -> f32 {
        let meta = self.meta.get(data);
        // The header draws the name and the type on one line, followed by the
        // sort affordance, so the width they need is their sum and not their
        // maximum — sizing to the max is what used to ellipsize every header.
        let name_units = meta.map(|meta| text_units(&meta.name)).unwrap_or(0);
        let type_units = meta.map(|meta| text_units(&meta.data_type)).unwrap_or(0);
        let header_width = name_units as f32 * 8.2
            + if type_units > 0 {
                type_units as f32 * 7.0 + 6.
            } else {
                0.
            }
            + 16. // sort glyph and its gap
            + if meta.map(|meta| meta.is_primary_key).unwrap_or(false) {
                16. // key marker and its gap
            } else {
                0.
            }
            + 20.; // cell padding, both sides
        let min_width = header_width.max(96.);
        // Values size the column too, but a long JSON or URL must not turn one
        // column into the whole viewport: past the cap it ellipsizes and the
        // row inspector is where the whole value is read.
        let longest = self
            .rows
            .iter()
            .take(200)
            .filter_map(|row| row.get(data))
            .map(|value| text_units(value.display_text(&self.null_display_text)))
            .max()
            .unwrap_or(0);
        let value_width = longest as f32 * 7.6 + 20.;
        value_width
            .max(min_width)
            .clamp(min_width, 460.)
            .max(min_width)
    }

    /// Forget the fit widths after the cell values behind them changed shape.
    /// A reload builds a fresh delegate anyway; this covers edits made in
    /// place, where the new text may need a wider column.
    pub(crate) fn clear_fit_widths(&mut self) {
        self.fit_widths.get_mut().clear();
    }

    pub(crate) fn effective_width(&self, data: usize) -> f32 {
        self.widths
            .borrow()
            .get(&data)
            .copied()
            .unwrap_or_else(|| self.base_width(data))
            * self.zoom
    }

    /// The width a column is actually laid out with. With field types on, the
    /// header has to hold the name, the type, the key marker and the sort
    /// affordance on one line; a column sized only for its values would
    /// ellipsize the header it was named after.
    pub(crate) fn column_width(&self, data: usize, cx: &App) -> f32 {
        let width = self.effective_width(data);
        match self.show_types {
            true => width.max(self.header_min_width(data, cx)),
            false => width,
        }
    }

    pub(crate) fn header_min_width(&self, data: usize, cx: &App) -> f32 {
        let Some(meta) = self.meta.get(data) else {
            return 0.;
        };
        let fonts = crate::fonts::active(cx);
        let text_system = cx.text_system();
        let font = gpui_kit::Font {
            family: fonts.data_family.clone(),
            ..Default::default()
        };
        let font_id = text_system.resolve_font(&font);
        let advance = |text: &str, size: f32| -> f32 {
            text.chars()
                .map(|ch| {
                    text_system
                        .advance(font_id, px(size), ch)
                        .map(|advance| f32::from(advance.width))
                        .unwrap_or(size * 0.6)
                })
                .sum()
        };
        let name = self.columns.get(data).unwrap_or(&meta.name);
        let name_width = advance(name, fonts.data_text_size() * self.zoom);
        let type_width = if meta.data_type.is_empty() {
            0.
        } else {
            advance(
                &meta.data_type.to_uppercase(),
                fonts.data_meta_size() * self.zoom,
            )
        };
        // The header lays out key + name + type + sort control in one row:
        // 9px left and 8px right padding, 4px between each child, a 16px key
        // glyph and a 20px sort control (a 16px glyph in a 2px hit padding).
        // The table also reserves its own 8px right padding for a sort icon
        // even when the delegate draws it, so the content box is that much
        // narrower. Two pixels of slack keep sub-pixel advances from
        // ellipsizing the last glyph.
        let children = 2 + usize::from(meta.is_primary_key) + usize::from(!meta.data_type.is_empty());
        let gaps = children.saturating_sub(1) as f32 * 4.;
        let glyphs = 20. + if meta.is_primary_key { 16. } else { 0. };
        let table_padding = 8.;
        (name_width + type_width + glyphs + gaps + 17. + table_padding + 2.).max(96.)
    }

    /// Width of the row-number column: as narrow as the largest visible row
    /// number allows. A fixed 52px column left a wide blank strip against the
    /// sidebar; sizing it to the digits keeps the grid flush to the left.
    pub(crate) fn row_header_width(&self) -> f32 {
        let digits = (self.row_offset + self.rows.len()).max(1).to_string().len();
        (digits as f32 * 8. + 14.).max(30.)
    }

    /// How wide a row's cells run: the row-number column and the columns drawn
    /// beside it. A row is capped at this, so its wash and hairline stop at the
    /// last column instead of running on to the edge of the viewport.
    pub(crate) fn content_width(&self, cx: &App) -> f32 {
        self.row_header_width()
            + (1..=self.visible_len())
                .filter_map(|view| self.view_to_data(view))
                .map(|data| self.column_width(data, cx))
                .sum::<f32>()
            // The last column absorbs what is left of the viewport, and a row
            // capped short of it would clip that column's cells.
            + self.stretch_extra(cx)
    }

    /// Space left after all visible columns and the row-number column. The
    /// last data column absorbs it so the grid never ends with an empty strip.
    pub(crate) fn stretch_extra(&self, cx: &App) -> f32 {
        let viewport = self.viewport.get();
        if viewport <= 1. || self.visible_len() == 0 {
            return 0.;
        }
        let data_width: f32 = (1..=self.visible_len())
            .filter_map(|view| self.view_to_data(view))
            .map(|data| self.column_width(data, cx))
            .sum();
        (viewport - self.row_header_width() - data_width - 1.).max(0.)
    }

    /// Whether `row_ix` is a real odd row that should take the zebra stripe.
    pub(crate) fn should_stripe_row(&self, row_ix: usize) -> bool {
        self.stripe && row_ix < self.rows.len() && row_ix % 2 != 0
    }
}

impl TableDelegate for GridDelegate {
    fn columns_count(&self, _: &App) -> usize {
        self.visible_len() + 1
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, index: usize, cx: &App) -> Column {
        // No padding on the column itself: the table applies it to its own
        // cell box, and everything laid out against that box -- the
        // cell-selection overlay, the editor -- then stops short of the
        // right-hand rule. The cells pad themselves instead, so the box and
        // the rule agree.

        if index == 0 {
            // Pinned, and padding-free: the table closes a fixed column with
            // its own divider, and a padding set here is applied to the cell
            // box, which made the header's fixed panel and the body's disagree
            // by exactly that padding. The cells pad themselves instead.
            return Column::new("#", "#")
                .width(px(self.row_header_width()))
                .resizable(false)
                .movable(false)
                .selectable(false)
                .fixed_left()
                .p_0();
        }
        let Some(data) = self.view_to_data(index) else {
            return Column::new("", "").width(px(0.)).resizable(false);
        };
        let name = self.columns.get(data).cloned().unwrap_or_default();
        let mut width = self.column_width(data, cx);
        if index == self.visible_len() {
            width += self.stretch_extra(cx);
        }
        // Explicit zero, not "unset": an unset padding falls back to the
        // size's own cell padding, which stacks with the inset the cells draw
        // and clips the header. Zero leaves the box flush with the column, and
        // the cells pad themselves.
        let mut column = Column::new(name.clone(), name)
            .width(px(width.clamp(60., 6000.)))
            .min_width(px(40.))
            .resizable(true)
            .movable(false)
            .paddings(gpui_kit::Edges {
                top: px(0.),
                right: px(0.),
                bottom: px(0.),
                left: px(0.),
            });
        if index <= self.frozen {
            column = column.fixed_left();
        }
        column
    }

    fn fit_column(
        &mut self,
        col_ix: usize,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> Option<gpui_kit::Pixels> {
        let data = self.view_to_data(col_ix)?;
        let zoom = self.zoom;
        let name_width = self
            .columns
            .get(data)
            .map(|name| name.chars().count() as f32 * 8.5)
            .unwrap_or(0.)
            * zoom;
        let meta = self.meta.get(data);
        let type_width = if self.show_types {
            meta.map(|meta| meta.data_type.chars().count() as f32 * 7.)
                .unwrap_or(0.)
                * zoom
        } else {
            0.
        };
        let comment_width = if self.show_comments {
            meta.map(|meta| meta.comment.chars().count() as f32 * 7.5)
                .unwrap_or(0.)
                * zoom
        } else {
            0.
        };
        let value_width = self
            .rows
            .iter()
            .filter_map(|row| row.get(data))
            .map(|value| {
                value.display_text(&self.null_display_text).chars().count() as f32 * 7.8 * zoom
            })
            .fold(0.0, f32::max);
        Some(px(name_width
            .max(type_width)
            .max(comment_width)
            .max(value_width)
            + 8.))
    }

    fn render_tr(
        &mut self,
        row_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let is_stripe_row = self.should_stripe_row(row_ix);
        let is_new = self.new_rows.contains(&row_ix);
        let is_deleted = self.deleted_rows.contains(&row_ix);
        let row_selected = if self.selection.has_selection(self.rows.len()) {
            self.selection.contains_row(row_ix, self.rows.len())
        } else {
            self.selected == row_ix
        };
        let wash = if row_selected {
            Some(crate::theme::row_selection())
        } else if is_new {
            Some(crate::theme::added_row())
        } else if is_deleted {
            Some(crate::theme::removed_row())
        } else {
            None
        };
        // Capped at the columns actually drawn: the table sizes every row to
        // its whole width, so a wash of the row's own would run on past the
        // last column over nothing. The wash is a child rather than the row's
        // background because the table applies its own hover to that
        // background and would replace the tint with grey.
        div()
            .id(("row", row_ix))
            .relative()
            .max_w(px(self.content_width(cx)))
            .when(is_stripe_row, |this| {
                this.bg(cx.theme().tokens.table_even)
            })
            .children(wash.map(|ink| {
                div()
                    .absolute()
                    .size_full()
                    .bg(Hsla::from(ink))
                    .into_any_element()
            }))
    }

    fn render_th(
        &mut self,
        col_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let muted = cx.theme().colors.muted_foreground;
        let fonts = crate::fonts::active(cx);
        let zoom = self.zoom;
        if col_ix == 0 {
            // The table reserves a sort icon's room on the right of every
            // header, which leaves this one off-centre unless the left side
            // reserves the same. The gutter draws no divider of its own.
            return div()
                .h_full()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .pl(px(12.))
                .text_size(px(fonts.data_meta_size() * zoom))
                .text_color(muted)
                .child("#")
                .into_any_element();
        }
        let Some(data_col) = self.view_to_data(col_ix) else {
            return div().into_any_element();
        };
        let name = self.columns.get(data_col).cloned().unwrap_or_default();
        let (data_type, comment) = self
            .meta
            .get(data_col)
            .map(|meta| (meta.data_type.clone(), meta.comment.clone()))
            .unwrap_or_default();
        let editable = self.editable;
        let has_pk = self.has_primary_key();
        let table = cx.entity();
        let app = self.app.clone();
        let foreground = cx.theme().colors.foreground;
        // The faint ink, not the muted one: a type is a caption to the name, and
        // at the muted ink's weight it competes with it.
        let type_color = crate::theme::faint_ink();
        let kind = self
            .show_types
            .then_some(data_type.as_str())
            .filter(|kind| !kind.is_empty());
        let comment = self
            .show_comments
            .then_some(comment.as_str())
            .filter(|comment| !comment.is_empty());
        let numeric = is_numeric_type(&data_type);
        let sort_state = self
            .sort_keys
            .iter()
            .rev()
            .find(|(key, _)| *key == data_col)
            .map(|(_, ascending)| *ascending);
        let sort_icon = match sort_state {
            Some(true) => crate::ui::icons::name::sort_up().text_color(foreground),
            Some(false) => crate::ui::icons::name::sort_down().text_color(foreground),
            None => crate::ui::icons::name::sortable().text_color(type_color),
        };
        let sort_app = app.clone();
        let sort_hover = cx.theme().colors.sidebar_accent;
        let sort_control = h_flex()
            .id(SharedString::from(format!("grid-sort-{data_col}")))
            .flex_shrink_0()
            .items_center()
            .when(!numeric, |this| this.ml_auto())
            .p(px(2.))
            .rounded(px(ui::tokens::CONTROL_RADIUS))
            .cursor_pointer()
            .hover(move |this| this.bg(sort_hover))
            .on_click(move |_, window, cx| {
                // The header selects the column; the glyph is its own hit
                // target and must not also change the selection.
                cx.stop_propagation();
                let _ = sort_app.update(cx, |app, cx| app.cycle_sort(data_col, window, cx));
            })
            .child(sort_icon)
            .into_any_element();
        div()
            .id(SharedString::from(format!("grid-header-{data_col}")))
            .h_full()
            .w_full()
            .flex()
            .items_center()
            .child(reference_header_cell(
                &name,
                kind,
                comment,
                self.meta
                    .get(data_col)
                    .map(|meta| meta.is_primary_key)
                    .unwrap_or(false),
                numeric,
                sort_control,
                type_color,
                foreground,
                &fonts,
                zoom,
            ))
            // A click on the header selects the column. The click is left to
            // bubble to the table's own header handler; sorting stays on the
            // cell context menu, where it cannot be mistaken for selection.
            .context_menu(move |menu, window, cx| {
                header_context_menu(
                    menu,
                    window,
                    cx,
                    app.clone(),
                    table.clone(),
                    data_col,
                    name.clone(),
                    editable,
                    has_pk,
                )
            })
            .into_any_element()
    }

    fn render_td(
        &mut self,
        row: usize,
        col: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let muted = cx.theme().colors.muted_foreground;
        let fonts = crate::fonts::active(cx);
        let zoom = self.zoom;
        if col == 0 {
            let number = div()
                .id(SharedString::from(format!("cell-num-{row}")))
                .h_full()
                .w_full()
                .flex()
                .items_center()
                .justify_end()
                .px(px(7.))
                .text_size(px(fonts.data_meta_size() * zoom))
                .text_color(muted)
                .font_family(fonts.data_family.clone())
                .font_features(tabular())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |table, event: &gpui_kit::MouseDownEvent, _, cx| {
                        if event.click_count == 1 {
                            let multi = {
                                let delegate = table.delegate_mut();
                                let fallback = delegate.selected;
                                let toggle = event.modifiers.platform || event.modifiers.control;
                                delegate
                                    .selection
                                    .begin_row(row, event.modifiers.shift, toggle, fallback);
                                delegate.selected = row;
                                delegate.selection.is_multi_row(delegate.rows.len())
                            };
                            if multi {
                                table.clear_selection(cx);
                            }
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_move(cx.listener(move |table, event: &gpui_kit::MouseMoveEvent, _, cx| {
                    if event.pressed_button == Some(gpui_kit::MouseButton::Left) {
                        let (changed, multi) = {
                            let delegate = table.delegate_mut();
                            let changed = delegate.selection.extend_to(row);
                            if changed {
                                delegate.selected = row;
                            }
                            (changed, delegate.selection.is_multi_row(delegate.rows.len()))
                        };
                        if changed {
                            if multi {
                                table.clear_selection(cx);
                            }
                            cx.notify();
                        }
                    } else if table.delegate_mut().selection.finish_drag() {
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|table, _, _, cx| {
                        if table.delegate_mut().selection.finish_drag() {
                            cx.notify();
                        }
                    }),
                )
                .child(format!("{}", self.row_offset + row + 1));
            if let Some(weak) = self.weak.clone() {
                let table = cx.entity();
                return number
                    .context_menu(move |menu, window, cx| {
                        row_context_menu(menu, window, cx, weak.clone(), table.clone(), row)
                    })
                    .into_any_element();
            }
            return number.into_any_element();
        }
        let Some(data_col) = self.view_to_data(col) else {
            return div().into_any_element();
        };
        let dirty = self.dirty.contains(&(row, data_col));
        let deleted = self.deleted_rows.contains(&row);
        if let Some(editing) = &self.editing {
            if editing.row == row && editing.col == data_col {
                let content = match &editing.editor {
                    // Transparent: the frame around the cell is ours, so the
                    // input must not draw a second, inset box of its own.
                    CellEditor::Text(input) => Input::new(input)
                        .appearance(false)
                        .bordered(false)
                        .bg(gpui_kit::transparent_black())
                        .border_color(gpui_kit::transparent_black())
                        .w_full()
                        .with_size(gpui_kit::component::Size::Size(px(
                            (fonts.data_text_size() * zoom + 12.).max(24.),
                        )))
                        .text_size(px(fonts.data_text_size() * zoom))
                        .font_family(fonts.data_family.clone())
                        .into_any_element(),
                    CellEditor::Date(state) => DatePicker::new(state)
                        .appearance(false)
                        .with_size(gpui_kit::component::Size::Size(px(
                            (fonts.data_text_size() * zoom + 12.).max(24.),
                        )))
                        .w_full()
                        .font_family(fonts.data_family.clone())
                        .text_size(px(fonts.data_text_size() * zoom))
                        .into_any_element(),
                    CellEditor::Time(state) => TimeField::new(state)
                        .with_size(gpui_kit::component::Size::Size(px(
                            (fonts.data_text_size() * zoom + 12.).max(24.),
                        )))
                        .font_family(fonts.data_family.clone())
                        .text_size(px(fonts.data_text_size() * zoom))
                        .bg(gpui_kit::transparent_black())
                        .border_color(gpui_kit::transparent_black())
                        .into_any_element(),
                };
                // Fills the cell exactly: an absolutely positioned box here
                // is laid out against the table's own cell wrapper, whose
                // padding shifted it off the column it belongs to.
                return div()
                    .relative()
                    .w_full()
                    .h_full()
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .when(col < self.visible_len(), |this| {
                        this.child(cell_rule(cx.theme().tokens.table_row_border.color))
                    })
                    .font_family(fonts.data_family.clone())
                    .text_size(px(fonts.data_text_size() * zoom))
                    .rounded(px(1.))
                    .border_1()
                    .border_color(cx.theme().colors.foreground)
                    .bg(crate::theme::raised())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(content)
                    .into_any_element();
            }
        }
        let cell_value = self
            .rows
            .get(row)
            .and_then(|cells| cells.get(data_col))
            .cloned()
            .unwrap_or_default();
        // Only a real SQL NULL renders with the NULL placeholder and muted
        // italic styling; literal text "NULL" is ordinary data.
        let is_null = cell_value.is_null();
        let display_text = cell_value.display_text(&self.null_display_text);
        let numeric = self
            .meta
            .get(data_col)
            .map(|meta| is_numeric_type(&meta.data_type))
            .unwrap_or(false);
        let column_name = self.columns.get(data_col).cloned().unwrap_or_default();
        // Cells paint no background: the row behind them carries the wash, so
        // every column shares one continuous band with no seam and no drift.
        // A changed value is the exception: an amber block marks the one
        // value that is pending inside a row that is otherwise untouched.
        let cell = div()
            .id(SharedString::from(format!("cell-body-{row}-{col}")))
            .relative()
            .h_full()
            .w_full()
            .flex()
            .items_center()
            .when(dirty, |this| this.bg(crate::theme::edited_cell()))
            // A border would inset the content and sit inside the column edge.
            // A rule of its own, one pixel wide on the boundary, lines up with
            // the header's and runs the height of the row. The last column
            // ends at the table's own edge, where a rule would read as a
            // narrow empty column.
            .when(col < self.visible_len(), |this| {
                this.child(cell_rule(cx.theme().tokens.table_row_border.color))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |table, event: &gpui_kit::MouseDownEvent, _, cx| {
                    if event.click_count == 1 {
                        let multi = {
                            let delegate = table.delegate_mut();
                            let fallback = delegate.selected;
                            let toggle = event.modifiers.platform || event.modifiers.control;
                            delegate
                                .selection
                                .begin_row(row, event.modifiers.shift, toggle, fallback);
                            delegate.selected = row;
                            delegate.selection.is_multi_row(delegate.rows.len())
                        };
                        if multi {
                            table.clear_selection(cx);
                        }
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |table, event: &gpui_kit::MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(gpui_kit::MouseButton::Left) {
                    let (changed, multi) = {
                        let delegate = table.delegate_mut();
                        let changed = delegate.selection.extend_to(row);
                        if changed {
                            delegate.selected = row;
                        }
                        (changed, delegate.selection.is_multi_row(delegate.rows.len()))
                    };
                    if changed {
                        if multi {
                            table.clear_selection(cx);
                        }
                        cx.notify();
                    }
                } else if table.delegate_mut().selection.finish_drag() {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|table, _, _, cx| {
                    if table.delegate_mut().selection.finish_drag() {
                        cx.notify();
                    }
                }),
            )
            .child(reference_body_cell(
                display_text,
                numeric,
                is_null,
                muted,
                &fonts,
                zoom,
            ))
            .when(dirty, |this| this.text_color(crate::theme::edited_ink()))
            // A row marked for deletion stays in place so the user can still
            // see what is about to go: the strike says the values are already
            // spoken for, without emptying the row before the commit.
            .when(deleted, |this| this.line_through());
        if let Some(weak) = self.weak.clone() {
            let table = cx.entity();
            return cell
                .context_menu(move |menu, window, cx| {
                    cell_context_menu(
                        menu,
                        window,
                        cx,
                        weak.clone(),
                        table.clone(),
                        row,
                        col,
                        data_col,
                        column_name.clone(),
                        cell_value.clone(),
                    )
                })
                .into_any_element();
        }
        cell.into_any_element()
    }

    fn render_last_empty_col(
        &mut self,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        // Nothing: the rows are capped at the columns they draw, so no wash or
        // hairline runs over this strip and there is nothing to mask here.
        div()
    }
}

impl GridDelegate {
    pub(crate) fn effective_selected_rows(&self) -> Vec<usize> {
        self.selection.effective_rows(self.selected, self.rows.len())
    }

    pub(crate) fn context_target_rows(&self, clicked_row: usize) -> Vec<usize> {
        let selected = self.effective_selected_rows();
        if selected.contains(&clicked_row) {
            selected
        } else if clicked_row < self.rows.len() {
            vec![clicked_row]
        } else {
            Vec::new()
        }
    }

    pub(crate) fn selected_row_count(&self) -> usize {
        self.effective_selected_rows().len()
    }

    fn visible_data_columns(&self) -> Vec<usize> {
        (1..=self.visible_len())
            .filter_map(|view_col| self.view_to_data(view_col))
            .collect()
    }

    pub(crate) fn selected_tsv(&self) -> Option<String> {
        let rows = self.effective_selected_rows();
        let data_cols = self.visible_data_columns();
        if rows.is_empty() || data_cols.is_empty() {
            return None;
        }
        let lines: Vec<String> = rows
            .into_iter()
            .map(|row| {
                data_cols
                    .iter()
                    .map(|&data_col| {
                        self.rows
                            .get(row)
                            .and_then(|cells| cells.get(data_col))
                            .map(|value| value.display_text(&self.null_display_text))
                            .unwrap_or("")
                    })
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect();
        Some(lines.join("\n"))
    }

    #[cfg(test)]
    pub(crate) fn selected_csv(&self) -> Option<String> {
        let rows = self.effective_selected_rows();
        if rows.is_empty() || self.visible_data_columns().is_empty() {
            return None;
        }
        Some(rows_copy_text(self, &rows, ColumnCopyFormat::CsvData))
    }

    #[cfg(test)]
    pub(crate) fn selected_json(&self) -> Option<String> {
        let rows = self.effective_selected_rows();
        if rows.is_empty() || self.visible_data_columns().is_empty() {
            return None;
        }
        Some(rows_copy_text(self, &rows, ColumnCopyFormat::Json))
    }
}

#[derive(Clone, Copy)]
enum ColumnCopyFormat {
    TsvData,
    TsvNames,
    TsvNamesData,
    CsvData,
    CsvNames,
    CsvNamesData,
    Json,
}

fn column_copy_text(delegate: &GridDelegate, data_col: usize, format: ColumnCopyFormat) -> String {
    let name = delegate.columns.get(data_col).cloned().unwrap_or_default();
    let values: Vec<String> = delegate
        .rows
        .iter()
        .map(|row| {
            row.get(data_col)
                .map(|value| value.display_text(&delegate.null_display_text).to_string())
                .unwrap_or_default()
        })
        .collect();
    let data = values.join("\n");
    match format {
        ColumnCopyFormat::TsvData => data,
        ColumnCopyFormat::TsvNames => name,
        ColumnCopyFormat::TsvNamesData => {
            if data.is_empty() {
                name
            } else {
                format!("{name}\n{data}")
            }
        }
        ColumnCopyFormat::CsvData => values
            .iter()
            .map(|value| csv_field(value))
            .collect::<Vec<_>>()
            .join("\n"),
        ColumnCopyFormat::CsvNames => csv_field(&name),
        ColumnCopyFormat::CsvNamesData => {
            let mut lines = vec![csv_field(&name)];
            lines.extend(values.iter().map(|value| csv_field(value)));
            lines.join("\n")
        }
        ColumnCopyFormat::Json => {
            let rows: Vec<serde_json::Value> = delegate
                .rows
                .iter()
                .map(|row| {
                    let mut object = serde_json::Map::new();
                    object.insert(
                        name.clone(),
                        row.get(data_col)
                            .map(CellValue::to_json_value)
                            .unwrap_or(serde_json::Value::Null),
                    );
                    serde_json::Value::Object(object)
                })
                .collect();
            serde_json::to_string_pretty(&rows).unwrap_or_default()
        }
    }
}

fn column_insert_sql(delegate: &GridDelegate, data_col: usize) -> Result<String, String> {
    let Some(connection) = delegate.connection.as_ref() else {
        return Err(tr("查询结果不支持生成 SQL").to_string());
    };
    let Some(table) = delegate.table_name.as_ref() else {
        return Err(tr("查询结果不支持生成 SQL").to_string());
    };
    let Some(name) = delegate.columns.get(data_col) else {
        return Err(tr("列不存在").to_string());
    };
    let data_type = delegate
        .meta
        .get(data_col)
        .map(|meta| meta.data_type.as_str())
        .unwrap_or_default();
    let mut out = String::new();
    for row in &delegate.rows {
        let value = row.get(data_col).cloned().unwrap_or_default();
        out.push_str(&format!(
            "INSERT INTO {} ({}) VALUES ({});\n",
            connection.quote(table),
            connection.quote(name),
            sql_literal(&value, data_type)
        ));
    }
    if out.is_empty() {
        Err(tr("当前列没有数据").to_string())
    } else {
        Ok(out)
    }
}

fn column_update_sql(delegate: &GridDelegate, data_col: usize) -> Result<String, String> {
    let Some(connection) = delegate.connection.as_ref() else {
        return Err(tr("查询结果不支持生成 SQL").to_string());
    };
    let Some(table) = delegate.table_name.as_ref() else {
        return Err(tr("查询结果不支持生成 SQL").to_string());
    };
    let Some(name) = delegate.columns.get(data_col) else {
        return Err(tr("列不存在").to_string());
    };
    let primary: Vec<usize> = delegate
        .meta
        .iter()
        .enumerate()
        .filter(|(_, meta)| meta.is_primary_key)
        .map(|(index, _)| index)
        .collect();
    if primary.is_empty() {
        return Err(tr("这张表没有主键，无法生成 Update 语句").to_string());
    }
    let data_type = delegate
        .meta
        .get(data_col)
        .map(|meta| meta.data_type.as_str())
        .unwrap_or_default();
    let mut out = String::new();
    for row in &delegate.rows {
        let predicates = primary
            .iter()
            .map(|index| {
                let meta = &delegate.meta[*index];
                let value = row.get(*index).cloned().unwrap_or(CellValue::Null);
                if value.is_null() {
                    format!("{} IS NULL", connection.quote(&meta.name))
                } else {
                    format!(
                        "{} = {}",
                        connection.quote(&meta.name),
                        sql_literal(&value, &meta.data_type)
                    )
                }
            })
            .collect::<Vec<_>>()
            .join(" AND ");
        let value = row.get(data_col).cloned().unwrap_or_default();
        out.push_str(&format!(
            "UPDATE {} SET {} = {} WHERE {};\n",
            connection.quote(table),
            connection.quote(name),
            sql_literal(&value, data_type),
            predicates
        ));
    }
    if out.is_empty() {
        Err(tr("当前列没有数据").to_string())
    } else {
        Ok(out)
    }
}

fn rows_copy_text(delegate: &GridDelegate, rows: &[usize], format: ColumnCopyFormat) -> String {
    let data_cols = delegate.visible_data_columns();
    let names: Vec<String> = data_cols
        .iter()
        .map(|&col| delegate.columns.get(col).cloned().unwrap_or_default())
        .collect();
    let tsv_names = names.join("\t");
    let csv_names = names
        .iter()
        .map(|value| csv_field(value))
        .collect::<Vec<_>>()
        .join(",");
    let tsv_rows: Vec<String> = rows
        .iter()
        .filter_map(|&row| delegate.rows.get(row))
        .map(|values| {
            data_cols
                .iter()
                .map(|&col| {
                    values
                        .get(col)
                        .map(|value| value.display_text(&delegate.null_display_text))
                        .unwrap_or("")
                })
                .collect::<Vec<_>>()
                .join("\t")
        })
        .collect();
    let csv_rows: Vec<String> = rows
        .iter()
        .filter_map(|&row| delegate.rows.get(row))
        .map(|values| {
            data_cols
                .iter()
                .map(|&col| {
                    let text = values
                        .get(col)
                        .map(|value| value.display_text(&delegate.null_display_text))
                        .unwrap_or("");
                    csv_field(text)
                })
                .collect::<Vec<_>>()
                .join(",")
        })
        .collect();
    match format {
        ColumnCopyFormat::TsvData => tsv_rows.join("\n"),
        ColumnCopyFormat::TsvNames => tsv_names,
        ColumnCopyFormat::TsvNamesData => {
            if tsv_rows.is_empty() {
                tsv_names
            } else {
                format!("{tsv_names}\n{}", tsv_rows.join("\n"))
            }
        }
        ColumnCopyFormat::CsvData => csv_rows.join("\n"),
        ColumnCopyFormat::CsvNames => csv_names,
        ColumnCopyFormat::CsvNamesData => {
            if csv_rows.is_empty() {
                csv_names
            } else {
                format!("{csv_names}\n{}", csv_rows.join("\n"))
            }
        }
        ColumnCopyFormat::Json => {
            let objects: Vec<serde_json::Value> = rows
                .iter()
                .filter_map(|&row| delegate.rows.get(row))
                .map(|values| {
                    let mut object = serde_json::Map::new();
                    for &col in &data_cols {
                        let name = delegate.columns.get(col).cloned().unwrap_or_default();
                        let value = values.get(col).cloned().unwrap_or_default();
                        let data_type = delegate
                            .meta
                            .get(col)
                            .map(|meta| meta.data_type.as_str())
                            .unwrap_or_default();
                        let json_val = serde_json::from_str::<serde_json::Value>(&json_cell_text(
                            &value, data_type,
                        ))
                        .unwrap_or_else(|_| value.to_json_value());
                        object.insert(name, json_val);
                    }
                    serde_json::Value::Object(object)
                })
                .collect();
            if objects.len() == 1 {
                serde_json::to_string_pretty(&objects[0]).unwrap_or_default()
            } else {
                serde_json::to_string_pretty(&objects).unwrap_or_default()
            }
        }
    }
}

fn rows_insert_sql(delegate: &GridDelegate, rows: &[usize]) -> Result<String, String> {
    let mut statements = Vec::with_capacity(rows.len());
    for &row in rows {
        statements.push(row_insert_sql(delegate, row)?);
    }
    if statements.is_empty() {
        Err(tr("行不存在").to_string())
    } else {
        Ok(statements.join("\n"))
    }
}

fn rows_update_sql(delegate: &GridDelegate, rows: &[usize]) -> Result<String, String> {
    let mut statements = Vec::with_capacity(rows.len());
    for &row in rows {
        statements.push(row_update_sql(delegate, row)?);
    }
    if statements.is_empty() {
        Err(tr("行不存在").to_string())
    } else {
        Ok(statements.join("\n"))
    }
}

fn row_insert_sql(delegate: &GridDelegate, row: usize) -> Result<String, String> {
    let Some(connection) = delegate.connection.as_ref() else {
        return Err(tr("查询结果不支持生成 SQL").to_string());
    };
    let Some(table) = delegate.table_name.as_ref() else {
        return Err(tr("查询结果不支持生成 SQL").to_string());
    };
    let Some(values) = delegate.rows.get(row) else {
        return Err(tr("行不存在").to_string());
    };
    insert_row_sql(connection, table, &delegate.columns, &delegate.meta, values)
        .map(|sql| format!("{sql};"))
}

fn row_update_sql(delegate: &GridDelegate, row: usize) -> Result<String, String> {
    let Some(connection) = delegate.connection.as_ref() else {
        return Err(tr("查询结果不支持生成 SQL").to_string());
    };
    let Some(table) = delegate.table_name.as_ref() else {
        return Err(tr("查询结果不支持生成 SQL").to_string());
    };
    let Some(values) = delegate.rows.get(row) else {
        return Err(tr("行不存在").to_string());
    };
    let primary: Vec<usize> = delegate
        .meta
        .iter()
        .enumerate()
        .filter(|(_, meta)| meta.is_primary_key)
        .map(|(index, _)| index)
        .collect();
    if primary.is_empty() {
        return Err(tr("这张表没有主键，无法生成 Update 语句").to_string());
    }
    let assignments: Vec<(String, String, CellValue)> = delegate
        .meta
        .iter()
        .enumerate()
        .filter(|(_, meta)| !meta.is_primary_key)
        .map(|(index, meta)| {
            (
                meta.name.clone(),
                meta.data_type.clone(),
                values.get(index).cloned().unwrap_or_default(),
            )
        })
        .collect();
    let keys: Vec<(String, String, CellValue)> = primary
        .iter()
        .map(|index| {
            let meta = &delegate.meta[*index];
            (
                meta.name.clone(),
                meta.data_type.clone(),
                values.get(*index).cloned().unwrap_or_default(),
            )
        })
        .collect();
    update_row_sql(connection, table, &assignments, &keys).map(|sql| format!("{sql};"))
}

fn row_context_menu(
    menu: PopupMenu,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
    app: gpui_kit::WeakEntity<Omdb>,
    table: Entity<TableState<GridDelegate>>,
    row: usize,
) -> PopupMenu {
    let mut menu = app_menu(menu, cx);
    let (zoom, has_pk, editable, target_rows) = {
        let delegate = table.read(cx).delegate();
        (
            delegate.zoom,
            delegate.meta.iter().any(|meta| meta.is_primary_key),
            delegate.editable,
            delegate.context_target_rows(row),
        )
    };
    let multi = target_rows.len() > 1;

    let add = app.clone();
    menu = menu.item(PopupMenuItem::new(tr("添加记录")).disabled(!editable).on_click(
        move |_, _, cx| {
            let _ = add.update(cx, |this, cx| this.add_row(cx));
        },
    ));

    let delete_label = if multi {
        trf(
            "删除选中行（{count} 行）",
            &[("count", target_rows.len().to_string())],
        )
    } else {
        tr("删除记录").to_string()
    };
    let remove = app.clone();
    let delete_rows = target_rows.clone();
    menu = menu.item(
        PopupMenuItem::new(delete_label)
            .disabled(!editable)
            .on_click(move |_, _, cx| {
                let _ = remove.update(cx, |this, cx| this.delete_rows(&delete_rows, cx));
            }),
    );

    menu = menu.separator();

    let copy_label = if multi {
        trf(
            "复制选中行（{count} 行）",
            &[("count", target_rows.len().to_string())],
        )
    } else {
        tr("复制").to_string()
    };
    let copy_table = table.clone();
    let copy_rows = target_rows.clone();
    menu = menu.item(PopupMenuItem::new(copy_label).on_click(move |_, _, cx| {
        let text = rows_copy_text(
            copy_table.read(cx).delegate(),
            &copy_rows,
            ColumnCopyFormat::TsvData,
        );
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
    }));

    let names_table = table.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("复制字段名称")).on_click(move |_, _, cx| {
            let names = names_table.read(cx).delegate().columns.join("\t");
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(names));
        }),
    );

    let submenu_table = table.clone();
    let submenu_app = app.clone();
    let submenu_rows = target_rows.clone();
    menu = menu.submenu(tr("复制为"), window, cx, move |menu, _window, cx| {
        let mut menu = app_menu(menu, cx);

        let insert_table = submenu_table.clone();
        let insert_app = submenu_app.clone();
        let insert_rows = submenu_rows.clone();
        menu = menu.item(PopupMenuItem::new(tr("Insert 语句")).on_click(move |_, _, cx| {
            let result = rows_insert_sql(insert_table.read(cx).delegate(), &insert_rows);
            match result {
                Ok(sql) => cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(sql)),
                Err(message) => {
                    let _ = insert_app.update(cx, |this, cx| this.show_notice(&message, cx));
                }
            }
        }));

        let update_table = submenu_table.clone();
        let update_app = submenu_app.clone();
        let update_rows = submenu_rows.clone();
        menu = menu.item(
            PopupMenuItem::new(tr("Update 语句"))
                .disabled(!has_pk)
                .on_click(move |_, _, cx| {
                    let result = rows_update_sql(update_table.read(cx).delegate(), &update_rows);
                    match result {
                        Ok(sql) => cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(sql)),
                        Err(message) => {
                            let _ =
                                update_app.update(cx, |this, cx| this.show_notice(&message, cx));
                        }
                    }
                }),
        );

        menu = menu.separator();
        for (label, format) in [
            (tr("制表符分隔值（数据）"), ColumnCopyFormat::TsvData),
            (tr("制表符分隔值（字段名称）"), ColumnCopyFormat::TsvNames),
            (
                tr("制表符分隔值（字段名称和数据）"),
                ColumnCopyFormat::TsvNamesData,
            ),
        ] {
            let copy_table = submenu_table.clone();
            let rows = submenu_rows.clone();
            menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                let text = rows_copy_text(copy_table.read(cx).delegate(), &rows, format);
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
            }));
        }

        menu = menu.separator();
        for (label, format) in [
            (tr("逗号分隔值（数据）"), ColumnCopyFormat::CsvData),
            (tr("逗号分隔值（字段名称）"), ColumnCopyFormat::CsvNames),
            (
                tr("逗号分隔值（字段名称和数据）"),
                ColumnCopyFormat::CsvNamesData,
            ),
        ] {
            let copy_table = submenu_table.clone();
            let rows = submenu_rows.clone();
            menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                let text = rows_copy_text(copy_table.read(cx).delegate(), &rows, format);
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
            }));
        }

        menu = menu.separator();
        let json_table = submenu_table.clone();
        let json_rows = submenu_rows.clone();
        menu = menu.item(PopupMenuItem::new("JSON").on_click(move |_, _, cx| {
            let text = rows_copy_text(
                json_table.read(cx).delegate(),
                &json_rows,
                ColumnCopyFormat::Json,
            );
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        }));

        menu
    });

    let export_label = if multi {
        trf(
            "导出选中行（{count} 行）",
            &[("count", target_rows.len().to_string())],
        )
    } else {
        tr("导出选中行").to_string()
    };
    let export_app = app.clone();
    let export_rows = target_rows.clone();
    menu = menu.submenu(export_label, window, cx, move |menu, _, cx| {
        let mut menu = app_menu(menu, cx);
        for format in ExportFormat::ALL {
            let app = export_app.clone();
            let rows = export_rows.clone();
            menu = menu.item(PopupMenuItem::new(format.label()).on_click(move |_, _, cx| {
                let _ = app.update(cx, |this, cx| {
                    this.export_selected_rows(rows.clone(), format, cx)
                });
            }));
        }
        menu
    });

    let paste_app = app.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("粘贴"))
            .disabled(!editable)
            .on_click(move |_, _, cx| {
                let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
                    return;
                };
                let first = text.lines().next().unwrap_or_default();
                let values: Vec<String> =
                    first.split('\t').map(|value| value.to_string()).collect();
                let _ = paste_app.update(cx, |this, cx| this.paste_row(row, &values, cx));
            }),
    );

    menu = menu.separator();

    let height_app = app.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("设置行高...")).on_click(move |_, window, cx| {
            let _ = height_app.update(cx, |this, cx| {
                this.open_width_dialog(WidthTarget::RowHeight, window, cx)
            });
        }),
    );

    let zoom_table = table.clone();
    let zoom_app = app.clone();
    menu.submenu(tr("缩放"), window, cx, move |menu, _window, cx| {
        let mut menu = app_menu(menu, cx);
        for &(label, value) in GRID_ZOOM_LEVELS {
            let table = zoom_table.clone();
            let app = zoom_app.clone();
            menu = menu.item(
                PopupMenuItem::new(label)
                    .checked((zoom - value).abs() < 0.001)
                    .on_click(move |_, _, cx| {
                        table.update(cx, |table, cx| {
                            table.delegate_mut().zoom = value;
                            table.refresh(cx);
                            cx.notify();
                        });
                        let _ = app.update(cx, |this, cx| {
                            this.grid_zoom = value;
                            this.persist_grid_settings(cx);
                            cx.notify();
                        });
                    }),
            );
        }
        menu
    })
}

/// The reference grid's header cell: the column's name, its type in a lighter
/// A header: the key marker, the name, its type, and the sort affordance, all
/// on one line. Every table in the app draws its headers through this so they
/// cannot drift apart.
///
/// The name takes its natural width and the type takes what is left of it, so a
/// narrow column ellipsizes the type before it costs the name a character. A
/// numeric column is laid out from the right, like the values under it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn reference_header_cell(
    name: &str,
    kind: Option<&str>,
    comment: Option<&str>,
    is_key: bool,
    numeric: bool,
    sort_control: gpui_kit::AnyElement,
    ink: Hsla,
    foreground: Hsla,
    fonts: &crate::fonts::Fonts,
    zoom: f32,
) -> gpui_kit::AnyElement {
    let name_and_type = h_flex()
        .w_full()
        .min_w_0()
        .items_center()
        .gap(px(4.))
        .when(numeric, |this| this.justify_end())
        .children(is_key.then(|| crate::ui::icons::name::key().text_color(crate::theme::key_ink())))
        .child(div().min_w_0().truncate().child(name.to_string()))
        .children(kind.filter(|kind| !kind.is_empty()).map(|kind| {
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(fonts.data_meta_size() * zoom))
                .text_color(ink)
                // Uppercase, as the reference draws it: a type is a tag, not a
                // word in a sentence, and the caps keep it from reading as part
                // of the column's name.
                .child(kind.to_uppercase())
        }))
        .child(sort_control);

    v_flex()
        .relative()
        .flex_1()
        .h_full()
        .min_w_0()
        .justify_center()
        .gap(px(1.))
        // A pixel more on the left than a body cell's padding: a header name
        // that did not allow for the rule would sit a pixel left of every value
        // under it.
        .pl(px(9.))
        .pr(px(8.))
        .overflow_hidden()
        .whitespace_nowrap()
        .font_family(fonts.data_family.clone())
        .text_size(px(fonts.data_text_size() * zoom))
        .text_color(foreground)
        .child(name_and_type)
        .when_some(comment, |this, comment| {
            this.child(
                div()
                    .w_full()
                    .min_w_0()
                    .truncate()
                    .text_size(px(fonts.data_meta_size() * zoom))
                    .text_color(ink)
                    .child(comment.to_string()),
            )
        })
        .into_any_element()
}

/// The one-pixel rule a body cell draws on its trailing boundary.
///
/// It sits in the cell's last pixel and reaches a pixel past the top and bottom
/// edges, so it meets the horizontal hairlines without a gap. The header's rule
/// is drawn by the table from that column's resize handle, and lands on the
/// same pixel, which is what keeps the two aligned through a scroll.
fn cell_rule(ink: Hsla) -> impl IntoElement {
    div()
        .absolute()
        .top(px(-1.))
        .bottom(px(-1.))
        .right(px(0.))
        .w(px(1.))
        .bg(ink)
}

/// A body cell with the reference's cell padding and ink.
pub(crate) fn reference_body_cell(
    text: &str,
    right_aligned: bool,
    is_null: bool,
    muted: Hsla,
    fonts: &crate::fonts::Fonts,
    zoom: f32,
) -> gpui_kit::AnyElement {
    div()
        .min_w_0()
        .flex_1()
        .truncate()
        .pl(px(8.))
        .pr(px(10.))
        .font_family(fonts.data_family.clone())
        .text_size(px(fonts.data_text_size() * zoom))
        .when(right_aligned, |this| {
            this.text_right().font_features(tabular())
        })
        .when(is_null, |this| this.text_color(muted).italic())
        .child(text.to_string())
        .into_any_element()
}

fn header_context_menu(
    menu: PopupMenu,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
    app: gpui_kit::WeakEntity<Omdb>,
    table: Entity<TableState<GridDelegate>>,
    data_col: usize,
    column_name: String,
    editable: bool,
    has_pk: bool,
) -> PopupMenu {
    let mut menu = app_menu(menu, cx);
    let (show_types, show_comments, zoom, frozen, is_frozen) = {
        let delegate = table.read(cx).delegate();
        (
            delegate.show_types,
            delegate.show_comments,
            delegate.zoom,
            delegate.frozen,
            delegate.is_frozen(data_col),
        )
    };

    let copy_table = table.clone();
    menu = menu.item(PopupMenuItem::new(tr("复制")).on_click(move |_, _, cx| {
        let text = column_copy_text(
            copy_table.read(cx).delegate(),
            data_col,
            ColumnCopyFormat::TsvData,
        );
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
    }));

    let name = column_name.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("复制字段名称")).on_click(move |_, _, cx| {
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(name.clone()));
        }),
    );

    let submenu_table = table.clone();
    let submenu_app = app.clone();
    menu = menu.submenu(tr("复制为"), window, cx, move |menu, window, cx| {
        let mut menu = app_menu(menu, cx);

        let insert_table = submenu_table.clone();
        let insert_app = submenu_app.clone();
        menu = menu.item(
            PopupMenuItem::new(tr("Insert 语句"))
                .disabled(!editable)
                .on_click(move |_, _, cx| {
                    let result = column_insert_sql(insert_table.read(cx).delegate(), data_col);
                    match result {
                        Ok(sql) => cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(sql)),
                        Err(message) => {
                            let _ =
                                insert_app.update(cx, |this, cx| this.show_notice(&message, cx));
                        }
                    }
                }),
        );

        let update_table = submenu_table.clone();
        let update_app = submenu_app.clone();
        menu = menu.item(
            PopupMenuItem::new(tr("Update 语句"))
                .disabled(!editable || !has_pk)
                .on_click(move |_, _, cx| {
                    let result = column_update_sql(update_table.read(cx).delegate(), data_col);
                    match result {
                        Ok(sql) => cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(sql)),
                        Err(message) => {
                            let _ =
                                update_app.update(cx, |this, cx| this.show_notice(&message, cx));
                        }
                    }
                }),
        );

        menu = menu.separator();
        for (label, format) in [
            (tr("制表符分隔值（数据）"), ColumnCopyFormat::TsvData),
            (tr("制表符分隔值（字段名称）"), ColumnCopyFormat::TsvNames),
            (
                tr("制表符分隔值（字段名称和数据）"),
                ColumnCopyFormat::TsvNamesData,
            ),
        ] {
            let copy_table = submenu_table.clone();
            menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                let text = column_copy_text(copy_table.read(cx).delegate(), data_col, format);
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
            }));
        }

        menu = menu.separator();
        for (label, format) in [
            (tr("逗号分隔值（数据）"), ColumnCopyFormat::CsvData),
            (tr("逗号分隔值（字段名称）"), ColumnCopyFormat::CsvNames),
            (
                tr("逗号分隔值（字段名称和数据）"),
                ColumnCopyFormat::CsvNamesData,
            ),
        ] {
            let copy_table = submenu_table.clone();
            menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                let text = column_copy_text(copy_table.read(cx).delegate(), data_col, format);
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
            }));
        }

        menu = menu.separator();
        let json_table = submenu_table.clone();
        menu = menu.item(PopupMenuItem::new("JSON").on_click(move |_, _, cx| {
            let text = column_copy_text(
                json_table.read(cx).delegate(),
                data_col,
                ColumnCopyFormat::Json,
            );
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        }));

        let _ = window;
        let _ = cx;
        menu
    });

    menu = menu.separator();

    let paste_app = app.clone();
    let paste_table = table.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("粘贴"))
            .disabled(!editable)
            .on_click(move |_, _, cx| {
                let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
                    return;
                };
                let start = paste_table
                    .read(cx)
                    .selected_cell()
                    .map(|(row, _)| row)
                    .or_else(|| paste_table.read(cx).selected_row())
                    .unwrap_or(0);
                let _ = paste_app.update(cx, |this, cx| {
                    let mut count = 0;
                    for (offset, line) in text.lines().enumerate() {
                        let row = start + offset;
                        if row >= this.rows.len() {
                            break;
                        }
                        this.stage_cell_value(row, data_col, CellValue::text(line), cx);
                        count += 1;
                    }
                    if count > 0 {
                        this.show_notice(&trf("已粘贴 {count} 行", &[("count", count.to_string())]), cx);
                    }
                });
            }),
    );

    menu = menu.separator();

    let dialog_app = app.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("显示或隐藏列...")).on_click(move |_, window, cx| {
            let _ = dialog_app.update(cx, |this, cx| {
                this.open_column_visibility(window, cx);
                cx.notify();
            });
        }),
    );

    let hide_app = app.clone();
    menu = menu.item(PopupMenuItem::new(tr("隐藏列")).on_click(move |_, window, cx| {
        let _ = hide_app.update(cx, |this, cx| {
            this.toggle_column_hidden(data_col, true, window, cx);
        });
    }));

    let freeze_table = table.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("冻结列"))
            .checked(is_frozen)
            .on_click(move |_, _, cx| {
                freeze_table.update(cx, |table, cx| {
                    if table.delegate().is_frozen(data_col) {
                        table.delegate_mut().unfreeze_column(data_col);
                    } else {
                        table.delegate_mut().freeze_column(data_col);
                    }
                    table.refresh(cx);
                    cx.notify();
                });
            }),
    );
    let unfreeze_table = table.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("解除所有冻结列"))
            .disabled(frozen == 0)
            .on_click(move |_, _, cx| {
                unfreeze_table.update(cx, |table, cx| {
                    table.delegate_mut().unfreeze_all();
                    table.refresh(cx);
                    cx.notify();
                });
            }),
    );

    menu = menu.separator();

    let width_app = app.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("设置列宽...")).on_click(move |_, window, cx| {
            let _ = width_app.update(cx, |this, cx| {
                this.open_width_dialog(WidthTarget::Column(data_col), window, cx)
            });
        }),
    );

    let all_width_app = app.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("设置所有列宽度...")).on_click(move |_, window, cx| {
            let _ = all_width_app.update(cx, |this, cx| {
                this.open_width_dialog(WidthTarget::All, window, cx)
            });
        }),
    );

    let fit_table = table.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("调整列宽以适应内容")).on_click(move |_, window, cx| {
            fit_table.update(cx, |table, cx| {
                if let Some(view) = table.delegate().data_to_view(data_col) {
                    table.fit_col(view, window, cx);
                }
            });
        }),
    );

    let fit_all_table = table.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("调整所有列的适合大小")).on_click(move |_, window, cx| {
            fit_all_table.update(cx, |table, cx| {
                let count = table.delegate().visible_len();
                for view in 1..=count {
                    table.fit_col(view, window, cx);
                }
            });
        }),
    );

    menu = menu.separator();

    let types_table = table.clone();
    let types_app = app.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("显示字段类型"))
            .checked(show_types)
            .on_click(move |_, _, cx| {
                let mut next = false;
                types_table.update(cx, |table, cx| {
                    {
                        let delegate = table.delegate_mut();
                        delegate.show_types = !delegate.show_types;
                        next = delegate.show_types;
                    }
                    table.refresh(cx);
                    cx.notify();
                });
                let _ = types_app.update(cx, |this, cx| {
                    this.grid_show_types = next;
                    this.persist_grid_settings(cx);
                    cx.notify();
                });
            }),
    );

    let comments_table = table.clone();
    let comments_app = app.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("显示注释"))
            .checked(show_comments)
            .on_click(move |_, _, cx| {
                let mut next = false;
                comments_table.update(cx, |table, cx| {
                    {
                        let delegate = table.delegate_mut();
                        delegate.show_comments = !delegate.show_comments;
                        next = delegate.show_comments;
                    }
                    table.refresh(cx);
                    cx.notify();
                });
                let _ = comments_app.update(cx, |this, cx| {
                    this.show_comments = next;
                    this.persist_grid_settings(cx);
                    cx.notify();
                });
            }),
    );

    menu = menu.separator();

    let zoom_table = table.clone();
    let zoom_app = app.clone();
    menu = menu.submenu(tr("缩放"), window, cx, move |menu, _window, cx| {
        let mut menu = app_menu(menu, cx);
        for &(label, value) in GRID_ZOOM_LEVELS {
            let table = zoom_table.clone();
            let app = zoom_app.clone();
            menu = menu.item(
                PopupMenuItem::new(label)
                    .checked((zoom - value).abs() < 0.001)
                    .on_click(move |_, _, cx| {
                        table.update(cx, |table, cx| {
                            table.delegate_mut().zoom = value;
                            table.refresh(cx);
                            cx.notify();
                        });
                        let _ = app.update(cx, |this, cx| {
                            this.grid_zoom = value;
                            this.persist_grid_settings(cx);
                            cx.notify();
                        });
                    }),
            );
        }
        menu
    });

    menu
}

fn cell_context_menu(
    menu: PopupMenu,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
    weak: gpui_kit::WeakEntity<Omdb>,
    table: Entity<TableState<GridDelegate>>,
    row: usize,
    _view_col: usize,
    col: usize,
    column: String,
    value: CellValue,
) -> PopupMenu {
    let mut menu = app_menu(menu, cx);
    let (editable, has_pk, data_type, target_rows, null_display_text) = {
        let delegate = table.read(cx).delegate();
        (
            delegate.editable,
            delegate.has_primary_key(),
            delegate
                .meta
                .get(col)
                .map(|meta| meta.data_type.clone())
                .unwrap_or_default(),
            delegate.context_target_rows(row),
            delegate.null_display_text.clone(),
        )
    };
    let multi = target_rows.len() > 1;
    let (multi_selected_tsv, multi_selected_csv, multi_selected_json) = if multi {
        let delegate = table.read(cx).delegate();
        (
            Some(rows_copy_text(
                delegate,
                &target_rows,
                ColumnCopyFormat::TsvData,
            )),
            Some(rows_copy_text(
                delegate,
                &target_rows,
                ColumnCopyFormat::CsvData,
            )),
            Some(rows_copy_text(
                delegate,
                &target_rows,
                ColumnCopyFormat::Json,
            )),
        )
    } else {
        (None, None, None)
    };

    let setter = weak.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("设置为空白字符串"))
            .disabled(!editable)
            .on_click(move |_, _, cx| {
                let _ = setter.update(cx, |this, cx| {
                    this.stage_cell_value(row, col, CellValue::Text(String::new()), cx)
                });
            }),
    );
    let setter = weak.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("设置为 NULL"))
            .disabled(!editable)
            .on_click(move |_, _, cx| {
                let _ = setter.update(cx, |this, cx| {
                    this.stage_cell_value(row, col, CellValue::Null, cx)
                });
            }),
    );

    let uuid_weak = weak.clone();
    menu = menu.submenu(tr("生成 UUID"), window, cx, move |menu, _, _cx| {
        let v4 = uuid_weak.clone();
        let v7 = uuid_weak.clone();
        menu.item(PopupMenuItem::new("UUID v4").on_click(move |_, _, cx| {
            let value = CellValue::text(uuid::Uuid::new_v4().to_string());
            let _ = v4.update(cx, |this, cx| this.stage_cell_value(row, col, value.clone(), cx));
        }))
        .item(PopupMenuItem::new("UUID v7").on_click(move |_, _, cx| {
            let value = CellValue::text(uuid::Uuid::now_v7().to_string());
            let _ = v7.update(cx, |this, cx| this.stage_cell_value(row, col, value.clone(), cx));
        }))
    });

    // Always enabled: inspection is available for every cell (read-only
    // connections, non-PK query results and pending-delete rows). The dialog
    // itself decides whether editing is allowed.
    let cell_editor = weak.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("查看 / 编辑单元格…")).on_click(move |_, window, cx| {
            let _ = cell_editor.update(cx, |this, cx| {
                this.open_cell_editor_dialog(row, col, window, cx)
            });
        }),
    );

    let add = weak.clone();
    let remove = weak.clone();
    let delete_rows = target_rows.clone();
    let delete_label = if multi {
        trf(
            "删除选中行（{count} 行）",
            &[("count", target_rows.len().to_string())],
        )
    } else {
        tr("删除记录...").to_string()
    };
    menu = menu
        .separator()
        .item(
            PopupMenuItem::new(tr("添加记录"))
                .disabled(!editable)
                .on_click(move |_, _, cx| {
                    let _ = add.update(cx, |this, cx| this.add_row(cx));
                }),
        )
        .item(
            PopupMenuItem::new(delete_label)
                .disabled(!editable)
                .on_click(move |_, _, cx| {
                    let _ = remove.update(cx, |this, cx| this.delete_rows(&delete_rows, cx));
                }),
        );

    let copy = multi_selected_tsv
        .unwrap_or_else(|| value.display_text(&null_display_text).to_string());
    let copy_label = if multi {
        trf(
            "复制选中行（{count} 行）",
            &[("count", target_rows.len().to_string())],
        )
    } else {
        tr("复制").to_string()
    };
    let copy_name = column.clone();
    menu = menu
        .separator()
        .item(PopupMenuItem::new(copy_label).on_click(move |_, _, cx| {
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(copy.clone()));
        }))
        .item(
            PopupMenuItem::new(tr("复制字段名称")).on_click(move |_, _, cx| {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(copy_name.clone()));
            }),
        );

    let copy_value = value.clone();
    let copy_data_type = data_type.clone();
    let copy_rows = target_rows.clone();
    let copy_table = table.clone();
    let copy_app = weak.clone();
    menu = menu.submenu(tr("复制为"), window, cx, move |menu, _, cx| {
        let mut menu = app_menu(menu, cx);
        let csv = multi_selected_csv
            .clone()
            .unwrap_or_else(|| csv_field(copy_value.display_text(&null_display_text)));
        let json = multi_selected_json
            .clone()
            .unwrap_or_else(|| json_cell_text(&copy_value, &copy_data_type));
        let sql = sql_literal(&copy_value, &copy_data_type);
        menu = menu
            .item(PopupMenuItem::new("CSV").on_click(move |_, _, cx| {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(csv.clone()));
            }))
            .item(PopupMenuItem::new("JSON").on_click(move |_, _, cx| {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(json.clone()));
            }));
        if multi {
            let insert_table = copy_table.clone();
            let insert_app = copy_app.clone();
            let insert_rows = copy_rows.clone();
            menu = menu.item(PopupMenuItem::new(tr("Insert 语句")).on_click(move |_, _, cx| {
                let result = rows_insert_sql(insert_table.read(cx).delegate(), &insert_rows);
                match result {
                    Ok(sql) => cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(sql)),
                    Err(message) => {
                        let _ = insert_app.update(cx, |this, cx| this.show_notice(&message, cx));
                    }
                }
            }));
            let update_table = copy_table.clone();
            let update_app = copy_app.clone();
            let update_rows = copy_rows.clone();
            menu = menu.item(
                PopupMenuItem::new(tr("Update 语句"))
                    .disabled(!has_pk)
                    .on_click(move |_, _, cx| {
                        let result = rows_update_sql(update_table.read(cx).delegate(), &update_rows);
                        match result {
                            Ok(sql) => cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(sql)),
                            Err(message) => {
                                let _ = update_app
                                    .update(cx, |this, cx| this.show_notice(&message, cx));
                            }
                        }
                    }),
            );
        } else {
            menu = menu.item(PopupMenuItem::new("SQL").on_click(move |_, _, cx| {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(sql.clone()));
            }));
        }
        menu
    });

    let export_label = if multi {
        trf(
            "导出选中行（{count} 行）",
            &[("count", target_rows.len().to_string())],
        )
    } else {
        tr("导出选中行").to_string()
    };
    let export_app = weak.clone();
    let export_rows = target_rows.clone();
    menu = menu.submenu(export_label, window, cx, move |menu, _, cx| {
        let mut menu = app_menu(menu, cx);
        for format in ExportFormat::ALL {
            let app = export_app.clone();
            let rows = export_rows.clone();
            menu = menu.item(PopupMenuItem::new(format.label()).on_click(move |_, _, cx| {
                let _ = app.update(cx, |this, cx| {
                    this.export_selected_rows(rows.clone(), format, cx)
                });
            }));
        }
        menu
    });

    let paste = weak.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("粘贴"))
            .disabled(!editable)
            .on_click(move |_, _, cx| {
                let text = cx.read_from_clipboard().and_then(|item| item.text());
                match text {
                    Some(text) => {
                        let _ = paste.update(cx, |this, cx| {
                            this.stage_cell_value(row, col, CellValue::text(text), cx)
                        });
                    }
                    None => {
                        let _ = paste.update(cx, |this, cx| this.show_notice(tr("剪贴板没有文本"), cx));
                    }
                }
            }),
    );

    let save = weak.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("保存数据为...")).on_click(move |_, _, cx| {
            let _ = save.update(cx, |this, cx| {
                this.export_table(ExportFormat::Csv, true, cx)
            });
        }),
    );

    menu = menu.separator();
    let toggle = weak.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("显示/隐藏筛选&排序")).on_click(move |_, _, cx| {
            let _ = toggle.update(cx, |this, cx| {
                this.filters_visible = !this.filters_visible;
                cx.notify();
            });
        }),
    );

    let filter = weak.clone();
    let clear_filter = weak.clone();
    menu = menu.submenu(tr("筛选"), window, cx, move |menu, _, _cx| {
        let by_value = filter.clone();
        let clear = clear_filter.clone();
        menu.item(
            PopupMenuItem::new(tr("按此值筛选")).on_click(move |_, window, cx| {
                let _ = by_value.update(cx, |this, cx| this.filter_by_cell(row, col, window, cx));
            }),
        )
        .item(
            PopupMenuItem::new(tr("清空筛选")).on_click(move |_, window, cx| {
                let _ = clear.update(cx, |this, cx| this.clear_where(window, cx));
            }),
        )
    });

    let sort = weak.clone();
    menu = menu.submenu(tr("排序"), window, cx, move |menu, _, _cx| {
        let asc = sort.clone();
        let desc = sort.clone();
        menu.item(PopupMenuItem::new(tr("升序")).on_click(move |_, window, cx| {
            let _ = asc.update(cx, |this, cx| this.sort_by_cell(col, true, window, cx));
        }))
        .item(PopupMenuItem::new(tr("降序")).on_click(move |_, window, cx| {
            let _ = desc.update(cx, |this, cx| this.sort_by_cell(col, false, window, cx));
        }))
    });

    let clear_all = weak.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("移除所有筛选 & 排序")).on_click(move |_, window, cx| {
            let _ = clear_all.update(cx, |this, cx| this.remove_filters(window, cx));
        }),
    );

    let zoom_app = weak.clone();
    let zoom_table = table.clone();
    menu = menu
        .separator()
        .submenu(tr("缩放"), window, cx, move |menu, _, cx| {
            let mut menu = app_menu(menu, cx);
            for &(label, value) in GRID_ZOOM_LEVELS {
                let app = zoom_app.clone();
                let table = zoom_table.clone();
                menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                    table.update(cx, |table, cx| {
                        table.delegate_mut().zoom = value;
                        table.refresh(cx);
                        cx.notify();
                    });
                    let _ = app.update(cx, |this, cx| {
                        this.grid_zoom = value;
                        this.persist_grid_settings(cx);
                        cx.notify();
                    });
                }));
            }
            menu
        });

    let refresh = weak.clone();
    menu.item(PopupMenuItem::new(tr("刷新")).on_click(move |_, window, cx| {
        let _ = refresh.update(cx, |this, cx| this.refresh_active(window, cx));
    }))
}

#[cfg(test)]
mod selection_tests {
    use super::*;

    fn test_delegate() -> GridDelegate {
        GridDelegate {
            columns: vec!["id".into(), "name".into(), "note".into()],
            rows: vec![
                vec![
                    CellValue::text("1"),
                    CellValue::text("alice"),
                    CellValue::text("a,b"),
                ],
                vec![CellValue::text("2"), CellValue::text("bob"), CellValue::Null],
                vec![
                    CellValue::text("3"),
                    CellValue::text("carol"),
                    CellValue::text("ok"),
                ],
            ],
            meta: vec![
                ColumnMeta {
                    name: "id".into(),
                    data_type: "INT".into(),
                    is_primary_key: true,
                    ..ColumnMeta::default()
                },
                ColumnMeta {
                    name: "name".into(),
                    data_type: "VARCHAR".into(),
                    ..ColumnMeta::default()
                },
                ColumnMeta {
                    name: "note".into(),
                    data_type: "TEXT".into(),
                    is_nullable: Some(true),
                    ..ColumnMeta::default()
                },
            ],
            show_comments: false,
            show_types: false,
            stripe: false,
            zoom: 1.0,
            null_display_text: "NULL".into(),
            hidden: HashSet::new(),
            widths: Rc::new(RefCell::new(HashMap::new())),
            viewport: Rc::new(Cell::new(800.0)),
            order: vec![0, 1, 2],
            frozen: 0,
            row_offset: 0,
            selected: 0,
            selection: GridSelection::default(),
            editing: None,
            dirty: HashSet::new(),
            new_rows: HashSet::new(),
            deleted_rows: HashSet::new(),
            weak: None,
            app: gpui_kit::WeakEntity::new_invalid(),
            connection: None,
            table_name: None,
            editable: false,
            sort_keys: Vec::new(),
            fit_widths: RefCell::new(HashMap::new()),
        }
    }

    #[test]
    fn grid_selection_normalizes_reverse_sweep_and_whole_row_mode() {
        let mut sel = GridSelection::default();
        sel.begin_row(2, false, false, 0);
        assert!(sel.extend_to(0));
        assert!(sel.finish_drag());
        assert_eq!(sel.selected_rows(3), vec![0, 1, 2]);
        assert!(sel.is_multi_row(3));
        assert!(sel.contains_row(1, 3));
        assert!(!sel.contains_row(3, 3));
    }

    #[test]
    fn grid_selection_shift_and_toggle_serializes_whole_rows_and_target_rows() {
        let mut delegate = test_delegate();
        delegate.selection.begin_row(0, false, false, 0);
        delegate.selection.finish_drag();
        delegate.selection.begin_row(1, true, false, 0);
        delegate.selection.finish_drag();

        assert_eq!(
            delegate.selected_tsv().as_deref(),
            Some("1\talice\ta,b\n2\tbob\tNULL")
        );
        assert_eq!(
            delegate.selected_csv().as_deref(),
            Some("1,alice,\"a,b\"\n2,bob,NULL")
        );
        let json: serde_json::Value =
            serde_json::from_str(&delegate.selected_json().unwrap()).unwrap();
        assert_eq!(json[0]["id"], 1);
        assert_eq!(json[0]["name"], "alice");
        assert_eq!(json[0]["note"], "a,b");
        assert_eq!(json[1]["id"], 2);
        assert_eq!(json[1]["name"], "bob");
        assert_eq!(json[1]["note"], serde_json::Value::Null);

        let conn = Connection {
            id: "c1".into(),
            name: "test".into(),
            db_type: "mysql".into(),
            driver_profile: None,
            default_schema: None,
            config: serde_json::json!({}),
        };
        delegate.connection = Some(conn);
        delegate.table_name = Some("users".into());
        let sql = rows_insert_sql(&delegate, &[0, 1]).unwrap();
        assert_eq!(sql.lines().count(), 2);
        assert!(sql.contains("alice") && sql.contains("bob"));

        // Cmd/Ctrl+Click adds row 2 and removes row 1 -> [0, 2]
        delegate.selection.begin_row(2, false, true, 1);
        delegate.selection.begin_row(1, false, true, 2);
        assert_eq!(delegate.effective_selected_rows(), vec![0, 2]);
        assert_eq!(delegate.context_target_rows(2), vec![0, 2]);
        assert_eq!(delegate.context_target_rows(1), vec![1]);
    }

    #[test]
    fn null_literal_null_and_empty_cells_render_copy_and_generate_sql_distinctly() {
        let mut delegate = test_delegate();
        delegate.null_display_text = "<null>".into();
        delegate.rows = vec![
            vec![CellValue::text("1"), CellValue::text("alice"), CellValue::Null],
            vec![CellValue::text("2"), CellValue::text("bob"), CellValue::text("NULL")],
            vec![CellValue::text("3"), CellValue::text("carol"), CellValue::text("")],
        ];
        delegate.sort_keys = vec![(2, false)];
        delegate.row_offset = 100;
        delegate.selection.begin_row(0, false, false, 0);
        delegate.selection.finish_drag();
        delegate.selection.begin_row(1, true, false, 0);
        delegate.selection.finish_drag();
        delegate.selection.begin_row(2, true, false, 0);
        delegate.selection.finish_drag();

        // Only SQL NULL is classified as NULL and rendered with the configured
        // placeholder; literal "NULL" and "" keep their exact text.
        let note = |row: usize| delegate.rows[row][2].clone();
        assert!(note(0).is_null());
        assert!(!note(1).is_null());
        assert!(!note(2).is_null());
        assert_eq!(note(0).display_text(&delegate.null_display_text), "<null>");
        assert_eq!(note(1).display_text(&delegate.null_display_text), "NULL");
        assert_eq!(note(2).display_text(&delegate.null_display_text), "");

        // Row copy: TSV/CSV use the NULL placeholder; JSON keeps JSON null.
        assert_eq!(
            delegate.selected_tsv().as_deref(),
            Some("1\talice\t<null>\n2\tbob\tNULL\n3\tcarol\t")
        );
        assert_eq!(
            delegate.selected_csv().as_deref(),
            Some("1,alice,<null>\n2,bob,NULL\n3,carol,")
        );
        let json: serde_json::Value =
            serde_json::from_str(&delegate.selected_json().unwrap()).unwrap();
        assert_eq!(json[0]["note"], serde_json::Value::Null);
        assert_eq!(json[1]["note"], "NULL");
        assert_eq!(json[2]["note"], "");

        // Column copy keeps the same three states.
        assert_eq!(
            column_copy_text(&delegate, 2, ColumnCopyFormat::TsvData),
            "<null>\nNULL\n"
        );
        let column_json: serde_json::Value = serde_json::from_str(&column_copy_text(
            &delegate,
            2,
            ColumnCopyFormat::Json,
        ))
        .unwrap();
        assert_eq!(column_json[0]["note"], serde_json::Value::Null);
        assert_eq!(column_json[1]["note"], "NULL");
        assert_eq!(column_json[2]["note"], "");

        // Endpoint metadata is text for every row even after paging/sorting.
        assert_eq!(delegate.row_offset, 100);
        assert_eq!(delegate.sort_keys, vec![(2, false)]);
        assert_eq!(delegate.effective_selected_rows(), vec![0, 1, 2]);

        // SQL copy: NULL vs 'NULL' vs ''.
        delegate.connection = Some(Connection {
            id: "c1".into(),
            name: "test".into(),
            db_type: "mysql".into(),
            driver_profile: None,
            default_schema: None,
            config: serde_json::json!({}),
        });
        delegate.table_name = Some("people".into());
        let insert_column = column_insert_sql(&delegate, 2).unwrap();
        assert!(insert_column.contains("VALUES (NULL);"));
        assert!(insert_column.contains("VALUES ('NULL');"));
        assert!(insert_column.contains("VALUES ('');"));
        let update_column = column_update_sql(&delegate, 2).unwrap();
        assert!(update_column.contains("`note` = NULL WHERE `id` = 1;"));
        assert!(update_column.contains("`note` = 'NULL' WHERE `id` = 2;"));
        assert!(update_column.contains("`note` = '' WHERE `id` = 3;"));

        let insert_rows = rows_insert_sql(&delegate, &[0, 1, 2]).unwrap();
        assert!(insert_rows.contains("'alice', NULL);"));
        assert!(insert_rows.contains("'bob', 'NULL');"));
        assert!(insert_rows.contains("'carol', '');"));
        let update_rows = rows_update_sql(&delegate, &[0, 1, 2]).unwrap();
        assert!(update_rows.contains("`note` = NULL WHERE `id` = 1;"));
        assert!(update_rows.contains("`note` = 'NULL' WHERE `id` = 2;"));
        assert!(update_rows.contains("`note` = '' WHERE `id` = 3;"));
    }

    #[test]
    fn should_stripe_row_only_marks_real_odd_rows() {
        let mut delegate = test_delegate();
        delegate.rows = vec![
            vec![CellValue::text("1"), CellValue::text("a"), CellValue::Null],
            vec![CellValue::text("2"), CellValue::text("b"), CellValue::Null],
            vec![CellValue::text("3"), CellValue::text("c"), CellValue::Null],
        ];
        assert!(!delegate.should_stripe_row(0));
        assert!(!delegate.should_stripe_row(1));
        assert!(!delegate.should_stripe_row(2));
        assert!(!delegate.should_stripe_row(3));

        delegate.stripe = true;
        assert!(!delegate.should_stripe_row(0));
        assert!(delegate.should_stripe_row(1));
        assert!(!delegate.should_stripe_row(2));
        assert!(!delegate.should_stripe_row(3));

        delegate.rows.truncate(1);
        assert!(!delegate.should_stripe_row(0));
        assert!(!delegate.should_stripe_row(1));
    }
}
