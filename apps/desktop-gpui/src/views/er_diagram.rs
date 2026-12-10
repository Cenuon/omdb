//! Interactive ER Diagram (`关系图 (ER)`) main-window tab.
//!
//! Renders a dotted workspace canvas with orthogonal physical/inferred
//! relationship lines behind theme- & glass-aware draggable table cards.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{canvas, fill, point, size, Bounds, Pixels};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::Disableable;
use gpui_kit::{Subscription, WeakEntity};

use crate::ui::controls::{accent_switch, compact_select, status_tag};
use crate::er_model::{
    self, card_height, compute_auto_layout, export_mermaid, export_svg, load_er_diagram,
    load_saved_layout, route_edges, save_layout, visible_column_indices, ErCardLayout,
    ErDiagramData, ErRelationKind, ErRoutedEdge, PersistedErLayout,
};
use crate::*;

const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 2.0;

#[derive(Clone, Debug)]
enum DragMode {
    Pan {
        start_screen: (f32, f32),
        orig_pan: (f32, f32),
    },
    Card {
        table: String,
        start_screen: (f32, f32),
        orig_pos: (f32, f32),
        moved: bool,
    },
}

#[derive(Clone, Debug)]
struct MoveAction {
    table: String,
    from: (f32, f32),
    to: (f32, f32),
}

pub(crate) struct ErDiagramView {
    main_app: WeakEntity<Omdb>,
    connection_id: String,
    connection_name: String,
    database: String,
    schema: String,
    focus_table: Option<String>,

    loading: bool,
    error: Option<String>,
    notice: Option<String>,

    data: ErDiagramData,
    layouts: HashMap<String, ErCardLayout>,
    routed_edges: Vec<ErRoutedEdge>,

    show_inferred: bool,
    show_comments: bool,
    zoom: f32,
    pan: (f32, f32),
    viewport_bounds: Rc<Cell<Bounds<Pixels>>>,

    selected_table: Option<String>,
    hovered_table: Option<String>,
    drag: Option<DragMode>,
    undo_stack: Vec<MoveAction>,
    redo_stack: Vec<MoveAction>,

    search: Entity<InputState>,
    query: String,
    _search: Subscription,
}

impl ErDiagramView {
    pub(crate) fn new(
        main_app: WeakEntity<Omdb>,
        connection_id: String,
        connection_name: String,
        database: String,
        schema: String,
        focus_table: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("定位表…")));
        let search_sub = cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            match event {
                InputEvent::Change => {
                    this.query = this.search.read(cx).value().to_string();
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    let q = this.search.read(cx).value().trim().to_ascii_lowercase();
                    if !q.is_empty() {
                        if let Some(table_name) = this
                            .data
                            .tables
                            .iter()
                            .find(|t| t.name.to_ascii_lowercase() == q)
                            .or_else(|| {
                                this.data
                                    .tables
                                    .iter()
                                    .find(|t| t.name.to_ascii_lowercase().contains(&q))
                            })
                            .map(|t| t.name.clone())
                        {
                            this.center_on_table(&table_name, cx);
                        }
                    }
                }
                _ => {}
            }
        });
        let mut view = Self {
            main_app,
            connection_id,
            connection_name,
            database,
            schema,
            focus_table,
            loading: false,
            error: None,
            notice: None,
            data: ErDiagramData::default(),
            layouts: HashMap::new(),
            routed_edges: Vec::new(),
            show_inferred: true,
            show_comments: true,
            zoom: 0.92,
            pan: (24.0, 24.0),
            viewport_bounds: Rc::new(Cell::new(Bounds::default())),
            selected_table: None,
            hovered_table: None,
            drag: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            search,
            query: String::new(),
            _search: search_sub,
        };
        view.reload(cx);
        view
    }

    pub(crate) fn center_on_table(&mut self, table_name: &str, cx: &mut Context<Self>) {
        self.selected_table = Some(table_name.to_string());
        if let Some(layout) = self.layouts.get(table_name) {
            let bounds = self.viewport_bounds.get();
            let vw = f32::from(bounds.size.width).max(800.0);
            let vh = f32::from(bounds.size.height).max(520.0);
            if self.zoom < 0.7 {
                self.zoom = 0.92;
            }
            let card_cx = layout.x + layout.width * 0.5;
            let card_cy = layout.y + 120.0;
            self.pan = (
                vw * 0.5 - card_cx * self.zoom,
                vh * 0.42 - card_cy * self.zoom,
            );
        }
        cx.notify();
    }

    pub(crate) fn reload(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.error = None;
        self.notice = None;
        cx.notify();

        let conn_id = self.connection_id.clone();
        let db = self.database.clone();
        let sch = self.schema.clone();
        let task = cx
            .background_executor()
            .spawn(async move { load_er_diagram(conn_id, db, sch) });

        cx.spawn(async move |weak, cx| {
            let res = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(data) => {
                        let saved = load_saved_layout(
                            &this.connection_id,
                            &this.database,
                            &this.schema,
                        );
                        let mut expanded = HashSet::new();
                        if let Some(s) = saved.as_ref() {
                            this.show_inferred = s.show_inferred;
                            this.show_comments = s.show_comments;
                            expanded = s.expanded.clone();
                        }

                        let mut layouts = compute_auto_layout(
                            &data,
                            &expanded,
                            this.show_inferred,
                            this.show_comments,
                        );
                        if let Some(s) = saved.as_ref() {
                            for (name, layout) in &mut layouts {
                                if let Some(&(px, py)) = s.positions.get(name) {
                                    layout.x = px;
                                    layout.y = py;
                                }
                                layout.expanded = s.expanded.contains(name);
                            }
                        }

                        this.data = data;
                        this.layouts = layouts;
                        this.undo_stack.clear();
                        this.redo_stack.clear();
                        this.recompute_routes();

                        if let Some(focus) = this.focus_table.take() {
                            this.center_on_table(&focus, cx);
                        } else if saved.is_none() {
                            this.fit_view(cx);
                        }
                    }
                    Err(err) => {
                        this.error = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn effective_comments(&self) -> bool {
        self.show_comments && self.zoom >= 0.50
    }

    fn recompute_routes(&mut self) {
        self.routed_edges = route_edges(
            &self.data,
            &self.layouts,
            self.show_inferred,
            self.effective_comments(),
        );
    }

    fn persist_layout(&self) {
        let mut positions = HashMap::new();
        let mut expanded = HashSet::new();
        for (name, l) in &self.layouts {
            positions.insert(name.clone(), (l.x, l.y));
            if l.expanded {
                expanded.insert(name.clone());
            }
        }
        let persisted = PersistedErLayout {
            positions,
            expanded,
            show_inferred: self.show_inferred,
            show_comments: self.show_comments,
        };
        let _ = save_layout(&self.connection_id, &self.database, &self.schema, &persisted);
    }

    fn reset_auto_layout(&mut self, cx: &mut Context<Self>) {
        let expanded: HashSet<String> = self
            .layouts
            .iter()
            .filter_map(|(k, v)| v.expanded.then_some(k.clone()))
            .collect();
        self.layouts = compute_auto_layout(
            &self.data,
            &expanded,
            self.show_inferred,
            self.show_comments,
        );
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.recompute_routes();
        self.persist_layout();
        self.fit_view(cx);
        self.notice = Some(tr("已重新自动排布关系图").to_string());
        cx.notify();
    }

    fn fit_view(&mut self, cx: &mut Context<Self>) {
        if self.data.tables.is_empty() {
            self.zoom = 0.92;
            self.pan = (24.0, 24.0);
            cx.notify();
            return;
        }
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;

        for t in &self.data.tables {
            if let Some(l) = self.layouts.get(&t.name) {
                let (vis, hidden) = visible_column_indices(
                    t,
                    &self.data.relations,
                    self.show_inferred,
                    l.expanded,
                );
                let h = card_height(t, &vis, hidden, l.expanded, self.show_comments);
                min_x = min_x.min(l.x);
                min_y = min_y.min(l.y);
                max_x = max_x.max(l.x + l.width);
                max_y = max_y.max(l.y + h);
            }
        }
        if min_x >= max_x || min_y >= max_y {
            return;
        }

        let bounds = self.viewport_bounds.get();
        let vw = f32::from(bounds.size.width).max(960.0);
        let vh = f32::from(bounds.size.height).max(600.0);
        let content_w = (max_x - min_x).max(200.0);
        let content_h = (max_y - min_y).max(200.0);
        let pad = 64.0;
        let zx = (vw - pad * 2.0) / content_w;
        let zy = (vh - pad * 2.0) / content_h;
        let prev_comments = self.effective_comments();
        self.zoom = zx.min(zy).clamp(MIN_ZOOM, 1.05);
        self.pan = (
            (vw - content_w * self.zoom) * 0.5 - min_x * self.zoom,
            (vh - content_h * self.zoom) * 0.5 - min_y * self.zoom,
        );
        if self.effective_comments() != prev_comments {
            self.recompute_routes();
        }
        cx.notify();
    }

    fn zoom_at_screen_point(&mut self, new_zoom: f32, screen_pt: (f32, f32), cx: &mut Context<Self>) {
        let clamped = new_zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        if (clamped - self.zoom).abs() < 0.001 {
            return;
        }
        let prev_comments = self.effective_comments();
        let world_x = (screen_pt.0 - self.pan.0) / self.zoom;
        let world_y = (screen_pt.1 - self.pan.1) / self.zoom;
        self.zoom = clamped;
        self.pan = (
            screen_pt.0 - world_x * self.zoom,
            screen_pt.1 - world_y * self.zoom,
        );
        if self.effective_comments() != prev_comments {
            self.recompute_routes();
        }
        cx.notify();
    }

    fn zoom_by_factor(&mut self, factor: f32, cx: &mut Context<Self>) {
        let bounds = self.viewport_bounds.get();
        let cx_pt = (
            f32::from(bounds.size.width).max(800.0) * 0.5,
            f32::from(bounds.size.height).max(520.0) * 0.5,
        );
        self.zoom_at_screen_point(self.zoom * factor, cx_pt, cx);
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(action) = self.undo_stack.pop() else {
            return;
        };
        if let Some(l) = self.layouts.get_mut(&action.table) {
            l.x = action.from.0;
            l.y = action.from.1;
        }
        self.redo_stack.push(action);
        self.recompute_routes();
        self.persist_layout();
        cx.notify();
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        let Some(action) = self.redo_stack.pop() else {
            return;
        };
        if let Some(l) = self.layouts.get_mut(&action.table) {
            l.x = action.to.0;
            l.y = action.to.1;
        }
        self.undo_stack.push(action);
        self.recompute_routes();
        self.persist_layout();
        cx.notify();
    }

    fn toggle_table_expanded(&mut self, table_name: &str, cx: &mut Context<Self>) {
        if let Some(l) = self.layouts.get_mut(table_name) {
            l.expanded = !l.expanded;
            self.recompute_routes();
            self.persist_layout();
            cx.notify();
        }
    }

    fn local_screen_pos(&self, window_pos: gpui::Point<Pixels>) -> (f32, f32) {
        let bounds = self.viewport_bounds.get();
        (
            f32::from(window_pos.x) - f32::from(bounds.origin.x),
            f32::from(window_pos.y) - f32::from(bounds.origin.y),
        )
    }

    fn export_to_file(&mut self, as_svg: bool, cx: &mut Context<Self>) {
        let ext = if as_svg { "svg" } else { "mmd" };
        let file_name = format!("{}-er.{ext}", safe_export_stem(&self.database));
        let is_dark = matches!(crate::theme::active().appearance, crate::theme::Appearance::Dark);
        let content = if as_svg {
            export_svg(
                &self.data,
                &self.layouts,
                &self.routed_edges,
                self.show_inferred,
                self.show_comments,
                is_dark,
            )
        } else {
            export_mermaid(&self.data, self.show_inferred)
        };
        let receiver = cx.prompt_for_new_path(&export_directory(), Some(&file_name));
        cx.spawn(async move |weak, cx| {
            let path = match receiver.await {
                Ok(Ok(Some(path))) => path,
                Ok(_) | Err(_) => return,
            };
            let res = std::fs::write(&path, content).map_err(|e| e.to_string());
            let _ = weak.update(cx, |this, cx| {
                match res {
                    Ok(()) => {
                        this.notice = Some(trf(
                            "已导出到 {path}",
                            &[("path", path.display().to_string())],
                        ));
                        this.error = None;
                    }
                    Err(err) => {
                        this.error = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn copy_mermaid(&mut self, cx: &mut Context<Self>) {
        let mmd = export_mermaid(&self.data, self.show_inferred);
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(mmd));
        self.notice = Some(tr("已复制 Mermaid ER 脚本到剪贴板").to_string());
        cx.notify();
    }
}

impl Render for ErDiagramView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let mono = crate::fonts::active(cx).query_family;
        let weak = cx.entity().downgrade();

        let focus_table = self
            .hovered_table
            .as_ref()
            .or(self.selected_table.as_ref())
            .cloned();

        let mut connected_tables: HashSet<String> = HashSet::new();
        if let Some(ft) = focus_table.as_ref() {
            connected_tables.insert(ft.clone());
            for edge in &self.routed_edges {
                if &edge.from_table == ft {
                    connected_tables.insert(edge.to_table.clone());
                } else if &edge.to_table == ft {
                    connected_tables.insert(edge.from_table.clone());
                }
            }
        }

        let fk_count = self
            .data
            .relations
            .iter()
            .filter(|r| r.kind == ErRelationKind::ForeignKey)
            .count();
        let inferred_count = self
            .data
            .relations
            .iter()
            .filter(|r| r.kind == ErRelationKind::Inferred)
            .count();

        // Search table dropdown
        let query_lower = self.query.trim().to_ascii_lowercase();
        let jump_tables: Vec<String> = self
            .data
            .tables
            .iter()
            .filter(|t| query_lower.is_empty() || t.name.to_ascii_lowercase().contains(&query_lower))
            .map(|t| t.name.clone())
            .collect();
        let selected_jump_label = self
            .selected_table
            .clone()
            .unwrap_or_else(|| tr("跳转表…").to_string());
        let w_jump = weak.clone();
        let jump_btn = compact_select("er-jump-table", selected_jump_label, false, None, cx)
            .disabled(self.loading || jump_tables.is_empty())
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopLeft, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                for name in &jump_tables {
                    let t_name = name.clone();
                    let w = w_jump.clone();
                    menu = menu.item(PopupMenuItem::new(name.clone()).on_click(
                        move |_, _, cx| {
                            let n = t_name.clone();
                            let _ = w.update(cx, |this, cx| this.center_on_table(&n, cx));
                        },
                    ));
                }
                menu
            });

        // Export dropdown
        let w_exp = weak.clone();
        let export_btn = compact_select("er-export-menu", tr("导出"), false, None, cx)
            .disabled(self.loading || self.data.tables.is_empty())
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                let w1 = w_exp.clone();
                menu = menu.item(PopupMenuItem::new(tr("导出 SVG…")).on_click(
                    move |_, _, cx| {
                        let _ = w1.update(cx, |this, cx| this.export_to_file(true, cx));
                    },
                ));
                let w2 = w_exp.clone();
                menu = menu.item(PopupMenuItem::new(tr("导出 Mermaid…")).on_click(
                    move |_, _, cx| {
                        let _ = w2.update(cx, |this, cx| this.export_to_file(false, cx));
                    },
                ));
                let w3 = w_exp.clone();
                menu.item(PopupMenuItem::new(tr("复制 Mermaid")).on_click(
                    move |_, _, cx| {
                        let _ = w3.update(cx, |this, cx| this.copy_mermaid(cx));
                    },
                ))
            });

        let w_inf = weak.clone();
        let w_cmt = weak.clone();

        // 1. Top Toolbar
        let toolbar = h_flex()
            .h_10()
            .px_3()
            .gap_2()
            .flex_none()
            .items_center()
            .bg(crate::theme::raised())
            .border_b_1()
            .border_color(colors.border)
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{} · {}", self.connection_name, self.database)),
            )
            .child(
                div().w(px(160.)).child(
                    Input::new(&self.search)
                        .appearance(false)
                        .bordered(true)
                        .small(),
                ),
            )
            .child(jump_btn)
            .child(div().flex_1())
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .child(
                        accent_switch("er-toggle-inferred", tr("逻辑关系"), self.show_inferred)
                            .on_click(move |v, _, cx| {
                                let v = *v;
                                let _ = w_inf.update(cx, |this, cx| {
                                    this.show_inferred = v;
                                    this.recompute_routes();
                                    this.persist_layout();
                                    cx.notify();
                                });
                            }),
                    )
                    .child(div().text_xs().child(tr("逻辑关系"))),
            )
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .child(
                        accent_switch("er-toggle-comments", tr("字段注释"), self.show_comments)
                            .on_click(move |v, _, cx| {
                                let v = *v;
                                let _ = w_cmt.update(cx, |this, cx| {
                                    this.show_comments = v;
                                    this.recompute_routes();
                                    this.persist_layout();
                                    cx.notify();
                                });
                            }),
                    )
                    .child(div().text_xs().child(tr("字段注释"))),
            )
            .child(export_btn)
            .child(
                Button::new("er-reload")
                    .ghost()
                    .small()
                    .loading(self.loading)
                    .label(tr("刷新"))
                    .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
            );

        // 2. Canvas layer (dotted grid + orthogonal solid/dashed edges)
        let zoom = self.zoom;
        let pan = self.pan;
        let edges_for_canvas = self.routed_edges.clone();
        let focus_for_canvas = focus_table.clone();
        let bounds_cell = self.viewport_bounds.clone();
        let dot_color = colors.border.opacity(0.65);
        let fk_color = colors.blue;
        let inf_color = colors.muted_foreground.opacity(0.7);

        let bg_canvas = canvas(
            move |bounds, _, _| {
                bounds_cell.set(bounds);
                bounds
            },
            move |bounds, _, window, _| {
                let ox = f32::from(bounds.origin.x);
                let oy = f32::from(bounds.origin.y);
                let w = f32::from(bounds.size.width);
                let h = f32::from(bounds.size.height);

                // Dotted grid
                if zoom >= 0.35 {
                    let step = (20.0 * zoom).max(10.0);
                    let start_x = pan.0.rem_euclid(step);
                    let start_y = pan.1.rem_euclid(step);
                    let mut x = start_x;
                    while x < w {
                        let mut y = start_y;
                        while y < h {
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(px(ox + x), px(oy + y)),
                                    size(px(1.5), px(1.5)),
                                ),
                                dot_color,
                            ));
                            y += step;
                        }
                        x += step;
                    }
                }

                // Orthogonal relationship edges
                for edge in &edges_for_canvas {
                    if edge.points.len() < 2 {
                        continue;
                    }
                    let attached = focus_for_canvas.as_ref().is_some_and(|ft| {
                        &edge.from_table == ft || &edge.to_table == ft
                    });
                    let dimmed = focus_for_canvas.is_some() && !attached;
                    let base_color = match edge.kind {
                        ErRelationKind::ForeignKey => fk_color,
                        ErRelationKind::Inferred => inf_color,
                    };
                    let color = if dimmed {
                        base_color.opacity(0.16)
                    } else if attached {
                        fk_color
                    } else {
                        base_color
                    };
                    let thickness = if attached { 2.0 } else { 1.35 };
                    let dashed = edge.kind == ErRelationKind::Inferred;

                    for seg in edge.points.windows(2) {
                        let sx1 = ox + seg[0].0 * zoom + pan.0;
                        let sy1 = oy + seg[0].1 * zoom + pan.1;
                        let sx2 = ox + seg[1].0 * zoom + pan.0;
                        let sy2 = oy + seg[1].1 * zoom + pan.1;

                        let horizontal = (sy1 - sy2).abs() <= (sx1 - sx2).abs();
                        if !dashed {
                            if horizontal {
                                let lx = sx1.min(sx2);
                                let lw = (sx1 - sx2).abs().max(thickness);
                                window.paint_quad(fill(
                                    Bounds::new(
                                        point(px(lx), px(sy1 - thickness * 0.5)),
                                        size(px(lw), px(thickness)),
                                    ),
                                    color,
                                ));
                            } else {
                                let ty = sy1.min(sy2);
                                let lh = (sy1 - sy2).abs().max(thickness);
                                window.paint_quad(fill(
                                    Bounds::new(
                                        point(px(sx1 - thickness * 0.5), px(ty)),
                                        size(px(thickness), px(lh)),
                                    ),
                                    color,
                                ));
                            }
                        } else {
                            let dash_len = (5.0 * zoom).max(3.5);
                            let gap_len = (4.0 * zoom).max(2.5);
                            if horizontal {
                                let lx = sx1.min(sx2);
                                let rx = sx1.max(sx2);
                                let mut cur = lx;
                                while cur < rx {
                                    let seg_w = (rx - cur).min(dash_len);
                                    window.paint_quad(fill(
                                        Bounds::new(
                                            point(px(cur), px(sy1 - thickness * 0.5)),
                                            size(px(seg_w), px(thickness)),
                                        ),
                                        color,
                                    ));
                                    cur += dash_len + gap_len;
                                }
                            } else {
                                let ty = sy1.min(sy2);
                                let by = sy1.max(sy2);
                                let mut cur = ty;
                                while cur < by {
                                    let seg_h = (by - cur).min(dash_len);
                                    window.paint_quad(fill(
                                        Bounds::new(
                                            point(px(sx1 - thickness * 0.5), px(cur)),
                                            size(px(thickness), px(seg_h)),
                                        ),
                                        color,
                                    ));
                                    cur += dash_len + gap_len;
                                }
                            }
                        }
                    }
                }
            },
        )
        .size_full();

        // 3. Cardinality badges ("1" / "N")
        let card_bg = crate::theme::card();
        let show_badges = zoom >= 0.45;
        let badge_elements: Vec<gpui_kit::AnyElement> = if show_badges {
            self.routed_edges
                .iter()
                .flat_map(|edge| {
                    let dimmed = focus_table.as_ref().is_some_and(|ft| {
                        &edge.from_table != ft && &edge.to_table != ft
                    });
                    let opacity = if dimmed { 0.25 } else { 1.0 };
                    [(edge.from_label, edge.from_badge), (edge.to_label, edge.to_badge)]
                        .into_iter()
                        .map(move |(label, (wx, wy))| {
                            let sx = wx * zoom + pan.0 - 8.0;
                            let sy = wy * zoom + pan.1 - 8.0;
                            div()
                                .absolute()
                                .left(px(sx))
                                .top(px(sy))
                                .w(px(16.))
                                .h(px(16.))
                                .rounded(px(ui::tokens::CONTROL_RADIUS))
                                .border_1()
                                .border_color(colors.border.opacity(opacity))
                                .bg(card_bg)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(10.))
                                .text_color(colors.foreground.opacity(opacity))
                                .child(label)
                                .into_any_element()
                        })
                })
                .collect()
        } else {
            Vec::new()
        };

        // 4. Table cards
        let show_col_comments = self.effective_comments();
        let show_col_types = zoom >= 0.40;
        let text_px = (12.0 * zoom).clamp(9.0, 14.0);
        let sub_px = (10.0 * zoom).clamp(8.0, 11.5);

        let mut involved_fk_cols: HashSet<(String, String)> = HashSet::new();
        for (_, rel) in er_model::active_relations(&self.data.relations, self.show_inferred) {
            involved_fk_cols.insert((
                rel.from_table.to_ascii_lowercase(),
                rel.from_column.to_ascii_lowercase(),
            ));
        }

        let mut card_elements: Vec<gpui_kit::AnyElement> = Vec::with_capacity(self.data.tables.len());
        for (t_ix, table) in self.data.tables.iter().enumerate() {
            let Some(layout) = self.layouts.get(&table.name) else {
                continue;
            };
            let sx = layout.x * zoom + pan.0;
            let sy = layout.y * zoom + pan.1;
            let sw = layout.width * zoom;

            let is_selected = self.selected_table.as_deref() == Some(table.name.as_str());
            let is_connected = focus_table.is_none() || connected_tables.contains(&table.name);
            let card_opacity = if is_connected { 1.0 } else { 0.38 };

            let (visible_cols, hidden_count) = visible_column_indices(
                table,
                &self.data.relations,
                self.show_inferred,
                layout.expanded,
            );

            let t_name = table.name.clone();
            let t_hover = table.name.clone();
            let t_drag = table.name.clone();
            let t_fold = table.name.clone();
            let orig_pos = (layout.x, layout.y);
            let w_card_drag = weak.clone();
            let w_hover = weak.clone();
            let w_fold = weak.clone();
            let main_weak = self.main_app.clone();
            let conn_id_open = self.connection_id.clone();
            let db_open = self.database.clone();

            let mut card = v_flex()
                .id(SharedString::from(format!("er-card-{t_ix}")))
                .absolute()
                .left(px(sx))
                .top(px(sy))
                .w(px(sw))
                .rounded(px(ui::tokens::CONTROL_RADIUS))
                .border_1()
                .border_color(if is_selected {
                    colors.blue
                } else {
                    colors.border.opacity(card_opacity)
                })
                .bg(card_bg)
                .shadow_sm()
                .overflow_hidden()
                .on_hover(move |hovered, _, cx| {
                    let h_name = t_hover.clone();
                    let _ = w_hover.update(cx, |this, cx| {
                        if *hovered {
                            this.hovered_table = Some(h_name);
                        } else if this.hovered_table.as_deref() == Some(h_name.as_str()) {
                            this.hovered_table = None;
                        }
                        cx.notify();
                    });
                });

            // Header strip (drag + double click to open table)
            let header_h = (er_model::HEADER_BASE_H
                + if show_col_comments && table.comment.is_some() {
                    er_model::TABLE_COMMENT_H
                } else {
                    0.0
                })
                * zoom;
            let header = v_flex()
                .id(SharedString::from(format!("er-card-hdr-{t_ix}")))
                .w_full()
                .h(px(header_h))
                .px_2p5()
                .justify_center()
                .bg(crate::theme::raised())
                .border_b_1()
                .border_color(colors.border)
                .cursor_grab()
                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    cx.stop_propagation();
                    if ev.click_count >= 2 {
                        let conn = conn_id_open.clone();
                        let db = db_open.clone();
                        let tbl = t_name.clone();
                        let _ = main_weak.update(cx, |app, cx| {
                            app.open_table(&conn, &db, &tbl, window, cx);
                        });
                        return;
                    }
                    let tbl = t_drag.clone();
                    let pos_win = ev.position;
                    let _ = w_card_drag.update(cx, |this, cx| {
                        let start_screen = this.local_screen_pos(pos_win);
                        this.selected_table = Some(tbl.clone());
                        this.drag = Some(DragMode::Card {
                            table: tbl,
                            start_screen,
                            orig_pos,
                            moved: false,
                        });
                        cx.notify();
                    });
                })
                .child(
                    h_flex()
                        .w_full()
                        .gap_1p5()
                        .items_center()
                        .child(crate::ui::icons::table(is_selected, (13.0 * zoom).clamp(10.0, 14.0)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_family(SharedString::from(mono.clone()))
                                .text_size(px(text_px))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.foreground.opacity(card_opacity))
                                .truncate()
                                .child(table.name.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .px_1()
                                .rounded(px(ui::tokens::CONTROL_RADIUS))
                                .border_1()
                                .border_color(colors.border)
                                .text_size(px(sub_px))
                                .text_color(colors.muted_foreground)
                                .child(table.columns.len().to_string()),
                        ),
                )
                .when(show_col_comments, |this| {
                    this.when_some(table.comment.clone(), |this, cmt| {
                        this.child(
                            div()
                                .text_size(px(sub_px))
                                .text_color(colors.muted_foreground)
                                .truncate()
                                .child(cmt),
                        )
                    })
                });

            card = card.child(header);

            // Columns
            let table_lower = table.name.to_ascii_lowercase();
            for idx in visible_cols {
                let Some(col) = table.columns.get(idx) else {
                    continue;
                };
                let is_fk = involved_fk_cols.contains(&(table_lower.clone(), col.name.to_ascii_lowercase()));
                let icon_size = (11.0 * zoom).clamp(9.0, 12.0);
                let row_h = (er_model::COL_BASE_H
                    + if show_col_comments && col.comment.is_some() {
                        er_model::COL_COMMENT_H
                    } else {
                        0.0
                    })
                    * zoom;
                let col_row = v_flex()
                    .w_full()
                    .h(px(row_h))
                    .px_2p5()
                    .justify_center()
                    .border_b_1()
                    .border_color(colors.border.opacity(0.4))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_1p5()
                            .items_center()
                            .when(col.is_primary_key, |this| {
                                this.child(
                                    crate::ui::icons::lucide(icondata_lu::LuKey, icon_size)
                                        .text_color(colors.warning),
                                )
                            })
                            .when(!col.is_primary_key && is_fk, |this| {
                                this.child(
                                    crate::ui::icons::lucide(icondata_lu::LuLink2, icon_size)
                                        .text_color(colors.blue),
                                )
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family(SharedString::from(mono.clone()))
                                    .text_size(px(text_px - 0.5))
                                    .text_color(colors.foreground.opacity(card_opacity))
                                    .truncate()
                                    .child(col.name.clone()),
                            )
                            .when(show_col_types, |this| {
                                this.child(
                                    div()
                                        .flex_none()
                                        .font_family(SharedString::from(mono.clone()))
                                        .text_size(px(sub_px))
                                        .text_color(colors.muted_foreground)
                                        .child(col.data_type.clone()),
                                )
                            }),
                    )
                    .when(show_col_comments, |this| {
                        this.when_some(col.comment.clone(), |this, cmt| {
                            this.child(
                                div()
                                    .text_size(px(sub_px - 0.5))
                                    .text_color(colors.muted_foreground.opacity(0.85))
                                    .truncate()
                                    .child(cmt),
                            )
                        })
                    });
                card = card.child(col_row);
            }

            if hidden_count > 0 || (layout.expanded && table.columns.len() > er_model::DEFAULT_VISIBLE_COLS) {
                let fold_label = if layout.expanded {
                    tr("收起多余字段").to_string()
                } else {
                    trf("展开其余 {count} 个字段", &[("count", hidden_count.to_string())])
                };
                card = card.child(
                    h_flex()
                        .id(SharedString::from(format!("er-card-fold-{t_ix}")))
                        .w_full()
                        .h(px(er_model::FOLD_BAR_H * zoom))
                        .px_2p5()
                        .items_center()
                        .justify_center()
                        .gap_1()
                        .cursor_pointer()
                        .hover(|s| s.bg(colors.sidebar_accent))
                        .text_size(px(sub_px))
                        .text_color(colors.muted_foreground)
                        .on_click(move |_, _, cx| {
                            let tbl = t_fold.clone();
                            let _ = w_fold.update(cx, |this, cx| this.toggle_table_expanded(&tbl, cx));
                        })
                        .child(fold_label),
                );
            }

            card_elements.push(card.into_any_element());
        }

        // 5. Bottom-left floating controls (Undo/Redo + Zoom/Fit/Reset)
        let floating_controls = v_flex()
            .absolute()
            .left(px(14.))
            .bottom(px(14.))
            .gap_2()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                v_flex()
                    .p_1()
                    .gap_0p5()
                    .rounded(px(ui::tokens::CONTROL_RADIUS))
                    .border_1()
                    .border_color(colors.border)
                    .bg(card_bg)
                    .shadow_sm()
                    .child(
                        Button::new("er-undo")
                            .ghost()
                            .xsmall()
                            .disabled(self.undo_stack.is_empty())
                            .icon(crate::ui::icons::lucide(icondata_lu::LuUndo2, 14.))
                            .omdb_tooltip(tr("撤销移动"))
                            .on_click(cx.listener(|this, _, _, cx| this.undo(cx))),
                    )
                    .child(
                        Button::new("er-redo")
                            .ghost()
                            .xsmall()
                            .disabled(self.redo_stack.is_empty())
                            .icon(crate::ui::icons::lucide(icondata_lu::LuRedo2, 14.))
                            .omdb_tooltip(tr("重做移动"))
                            .on_click(cx.listener(|this, _, _, cx| this.redo(cx))),
                    ),
            )
            .child(
                v_flex()
                    .p_1()
                    .gap_0p5()
                    .rounded(px(ui::tokens::CONTROL_RADIUS))
                    .border_1()
                    .border_color(colors.border)
                    .bg(card_bg)
                    .shadow_sm()
                    .child(
                        Button::new("er-zoom-in")
                            .ghost()
                            .xsmall()
                            .icon(crate::ui::icons::lucide(icondata_lu::LuZoomIn, 14.))
                            .omdb_tooltip(tr("放大"))
                            .on_click(cx.listener(|this, _, _, cx| this.zoom_by_factor(1.15, cx))),
                    )
                    .child(
                        Button::new("er-zoom-out")
                            .ghost()
                            .xsmall()
                            .icon(crate::ui::icons::lucide(icondata_lu::LuZoomOut, 14.))
                            .omdb_tooltip(tr("缩小"))
                            .on_click(cx.listener(|this, _, _, cx| this.zoom_by_factor(1.0 / 1.15, cx))),
                    )
                    .child(
                        Button::new("er-fit-view")
                            .ghost()
                            .xsmall()
                            .icon(crate::ui::icons::lucide(icondata_lu::LuMaximize2, 14.))
                            .omdb_tooltip(tr("适配画布"))
                            .on_click(cx.listener(|this, _, _, cx| this.fit_view(cx))),
                    )
                    .child(
                        Button::new("er-reset-layout")
                            .ghost()
                            .xsmall()
                            .icon(crate::ui::icons::lucide(icondata_lu::LuRotateCcw, 14.))
                            .omdb_tooltip(tr("重新自动排布"))
                            .on_click(cx.listener(|this, _, _, cx| this.reset_auto_layout(cx))),
                    ),
            );

        // 6. Bottom-right compact status pill
        let status_pill = h_flex()
            .absolute()
            .right(px(14.))
            .bottom(px(14.))
            .px_2p5()
            .py_1()
            .gap_2()
            .rounded(px(ui::tokens::CONTROL_RADIUS))
            .border_1()
            .border_color(colors.border)
            .bg(card_bg)
            .text_xs()
            .text_color(colors.muted_foreground)
            .child(format!("{}%", (self.zoom * 100.0).round() as i32))
            .child(trf(
                "{tables} 表 · {fk} 外键 · {inferred} 推断",
                &[
                    ("tables", self.data.tables.len().to_string()),
                    ("fk", fk_count.to_string()),
                    ("inferred", inferred_count.to_string()),
                ],
            ))
            .when_some(self.error.clone(), |this, err| {
                this.child(status_tag(err, colors.danger, colors))
            })
            .when(self.error.is_none(), |this| {
                this.when_some(self.notice.clone(), |this, msg| {
                    this.child(status_tag(msg, colors.success, colors))
                })
            });

        // 7. Interactive viewport
        let viewport = div()
            .id("er-diagram-viewport")
            .flex_1()
            .min_h_0()
            .w_full()
            .relative()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                    let pos = this.local_screen_pos(ev.position);
                    this.selected_table = None;
                    this.drag = Some(DragMode::Pan {
                        start_screen: pos,
                        orig_pan: this.pan,
                    });
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| {
                let Some(drag) = this.drag.clone() else {
                    return;
                };
                if !ev.dragging() {
                    this.drag = None;
                    return;
                }
                let pos = this.local_screen_pos(ev.position);
                match drag {
                    DragMode::Pan {
                        start_screen,
                        orig_pan,
                    } => {
                        this.pan = (
                            orig_pan.0 + (pos.0 - start_screen.0),
                            orig_pan.1 + (pos.1 - start_screen.1),
                        );
                        cx.notify();
                    }
                    DragMode::Card {
                        table,
                        start_screen,
                        orig_pos,
                        moved: _,
                    } => {
                        let dx = (pos.0 - start_screen.0) / this.zoom;
                        let dy = (pos.1 - start_screen.1) / this.zoom;
                        if dx.abs() > 1.5 || dy.abs() > 1.5 {
                            if let Some(l) = this.layouts.get_mut(&table) {
                                l.x = orig_pos.0 + dx;
                                l.y = orig_pos.1 + dy;
                            }
                            this.drag = Some(DragMode::Card {
                                table,
                                start_screen,
                                orig_pos,
                                moved: true,
                            });
                            this.recompute_routes();
                            cx.notify();
                        }
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if let Some(DragMode::Card {
                        table,
                        orig_pos,
                        moved: true,
                        ..
                    }) = this.drag.take()
                    {
                        if let Some(l) = this.layouts.get(&table) {
                            let new_pos = (l.x, l.y);
                            if (new_pos.0 - orig_pos.0).abs() > 1.0
                                || (new_pos.1 - orig_pos.1).abs() > 1.0
                            {
                                this.undo_stack.push(MoveAction {
                                    table,
                                    from: orig_pos,
                                    to: new_pos,
                                });
                                this.redo_stack.clear();
                                this.persist_layout();
                            }
                        }
                        cx.notify();
                    } else {
                        this.drag = None;
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if let Some(DragMode::Card {
                        table,
                        orig_pos,
                        moved: true,
                        ..
                    }) = this.drag.take()
                    {
                        if let Some(l) = this.layouts.get(&table) {
                            let new_pos = (l.x, l.y);
                            this.undo_stack.push(MoveAction {
                                table,
                                from: orig_pos,
                                to: new_pos,
                            });
                            this.redo_stack.clear();
                            this.persist_layout();
                        }
                        cx.notify();
                    } else {
                        this.drag = None;
                    }
                }),
            )
            .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, _, cx| {
                let dy = match ev.delta {
                    gpui::ScrollDelta::Pixels(p) => f32::from(p.y) * 0.0025,
                    gpui::ScrollDelta::Lines(l) => l.y * 0.08,
                };
                if dy.abs() > f32::EPSILON {
                    let pt = this.local_screen_pos(ev.position);
                    let factor = (1.0 + dy).clamp(0.85, 1.18);
                    this.zoom_at_screen_point(this.zoom * factor, pt, cx);
                }
            }))
            .child(bg_canvas)
            .children(badge_elements)
            .children(card_elements)
            .when(self.loading && self.data.tables.is_empty(), |this| {
                this.child(
                    v_flex()
                        .size_full()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .text_sm()
                                .text_color(colors.muted_foreground)
                                .child(tr("正在分析表结构与外键关系…")),
                        ),
                )
            })
            .when(!self.loading && self.data.tables.is_empty() && self.error.is_none(), |this| {
                this.child(
                    v_flex()
                        .size_full()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .text_sm()
                                .text_color(colors.muted_foreground)
                                .child(tr("该数据库中没有可展示的表")),
                        ),
                )
            })
            .child(floating_controls)
            .child(status_pill);

        v_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .bg(crate::theme::grid_surface(cx))
            .child(toolbar)
            .child(viewport)
    }
}

impl Omdb {
    pub(crate) fn open_er_diagram_tab(
        &mut self,
        connection_id: &str,
        database: &str,
        focus_table: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(connection) = self
            .connections
            .iter()
            .find(|c| c.id == connection_id)
            .cloned()
        else {
            return;
        };
        let schema = self.database_schema(&connection, database);
        let key = format!("er:{connection_id}:{database}");
        let focus_owned = focus_table.map(ToOwned::to_owned);

        self.save_active_query_result();
        self.save_active_table_result();
        let tab_index = if let Some(index) = self.tabs.iter().position(|tab| tab.key == key) {
            if let Some(tbl) = focus_owned.as_deref() {
                if let Some(view) = self.er_diagram_tabs.get(&key) {
                    view.update(cx, |v, cx| v.center_on_table(tbl, cx));
                }
            }
            index
        } else {
            let main_weak = cx.entity().downgrade();
            let conn_id_owned = connection_id.to_string();
            let conn_name_owned = connection.name.clone();
            let db_owned = database.to_string();
            let view = cx.new(|cx| {
                ErDiagramView::new(
                    main_weak,
                    conn_id_owned,
                    conn_name_owned,
                    db_owned,
                    schema.clone(),
                    focus_owned,
                    window,
                    cx,
                )
            });
            self.er_diagram_tabs.insert(key.clone(), view);
            self.tabs.push(Tab {
                kind: TabKind::ErDiagram,
                key,
                title: trf("关系图 · {db}", &[("db", database.to_string())]),
                connection_id: connection_id.to_string(),
                database: database.to_string(),
                schema,
                table: String::new(),
            });
            self.tabs.len() - 1
        };

        self.cancel_running_query();
        self.show_query = false;
        self.hide_props_now(cx);
        self.active = Some(tab_index);
        self.tab_scroll.scroll_to_item(tab_index);
        self.close_query_menus();
        cx.notify();
    }

    pub(crate) fn open_active_er_diagram_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self
            .active
            .and_then(|idx| self.tabs.get(idx))
            .filter(|tab| !tab.connection_id.is_empty() && !tab.database.is_empty())
            .cloned()
        {
            let focus = (!tab.table.is_empty()).then_some(tab.table.as_str());
            self.open_er_diagram_tab(&tab.connection_id, &tab.database, focus, window, cx);
            return;
        }
        if let Some(query) = self
            .active_query
            .and_then(|idx| self.queries.get(idx))
            .filter(|q| !q.connection_id.is_empty() && !q.database.is_empty())
            .cloned()
        {
            self.open_er_diagram_tab(&query.connection_id, &query.database, None, window, cx);
            return;
        }
        self.show_notice(tr("请先打开一个数据库或表，再打开关系图"), cx);
    }

    pub(crate) fn er_diagram_pane(&self, tab: &Tab, _cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        match self.er_diagram_tabs.get(&tab.key) {
            Some(view) => view.clone().into_any_element(),
            None => div().into_any_element(),
        }
    }
}
