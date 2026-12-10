//! ER Diagram model, metadata loader, logical FK inference, automatic layered
//! layout, orthogonal edge routing, persistence, and SVG/Mermaid export.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use omdb_core::schema::{
    get_columns_core, list_foreign_keys_core, list_foreign_keys_for_database_core,
    list_indexes_core, list_tables_core,
};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::backend::{data_dir, runtime_handle, state};

pub(crate) const CARD_WIDTH: f32 = 264.0;
pub(crate) const DEFAULT_VISIBLE_COLS: usize = 10;
pub(crate) const HEADER_BASE_H: f32 = 38.0;
pub(crate) const TABLE_COMMENT_H: f32 = 16.0;
pub(crate) const COL_BASE_H: f32 = 26.0;
pub(crate) const COL_COMMENT_H: f32 = 14.0;
pub(crate) const FOLD_BAR_H: f32 = 28.0;

#[derive(Clone, Debug)]
pub(crate) struct ErColumn {
    pub name: String,
    pub data_type: String,
    pub comment: Option<String>,
    pub is_primary_key: bool,
    pub is_unique: bool,
    pub is_nullable: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct ErTable {
    pub name: String,
    pub comment: Option<String>,
    pub columns: Vec<ErColumn>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ErRelationKind {
    ForeignKey,
    Inferred,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ErCardinality {
    OneToOne,
    OneToMany,
}

#[derive(Clone, Debug)]
pub(crate) struct ErRelation {
    pub id: String,
    pub from_table: String,
    pub from_column: String,
    pub to_table: String,
    pub to_column: String,
    pub kind: ErRelationKind,
    pub cardinality: ErCardinality,
    pub constraint_name: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ErDiagramData {
    pub tables: Vec<ErTable>,
    pub relations: Vec<ErRelation>,
}

#[derive(Clone, Debug)]
pub(crate) struct ErCardLayout {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub expanded: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct ErRoutedEdge {
    pub relation_index: usize,
    pub from_table: String,
    pub to_table: String,
    pub points: Vec<(f32, f32)>,
    pub from_label: &'static str,
    pub to_label: &'static str,
    pub from_badge: (f32, f32),
    pub to_badge: (f32, f32),
    pub kind: ErRelationKind,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub(crate) struct PersistedErLayout {
    pub positions: HashMap<String, (f32, f32)>,
    pub expanded: HashSet<String>,
    #[serde(default = "default_true")]
    pub show_inferred: bool,
    #[serde(default = "default_true")]
    pub show_comments: bool,
}

const fn default_true() -> bool {
    true
}

fn block_on_core<T, F>(future: F) -> Result<T, String>
where
    F: std::future::Future<Output = Result<T, String>> + Send + 'static,
    T: Send + 'static,
{
    let handle = runtime_handle()?;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    handle.spawn(async move {
        let _ = tx.send(future.await);
    });
    rx.recv()
        .unwrap_or_else(|_| Err(crate::tr("ER 关系图元数据加载任务意外中止").to_string()))
}

fn column_type_family(data_type: &str) -> &'static str {
    let base = data_type
        .trim()
        .split(['(', ' '])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if base.contains("int")
        || matches!(
            base.as_str(),
            "serial" | "bigserial" | "smallserial" | "number" | "numeric" | "decimal"
        )
    {
        "int"
    } else if base.contains("char")
        || base.contains("text")
        || base.contains("uuid")
        || base.contains("clob")
        || base == "string"
    {
        "str"
    } else {
        "other"
    }
}

fn singular_candidates(stem: &str) -> Vec<String> {
    let s = stem.to_ascii_lowercase();
    let mut out = vec![s.clone(), format!("{s}s"), format!("{s}es")];
    if let Some(base) = s.strip_suffix('y') {
        out.push(format!("{base}ies"));
    }
    for prefix in ["sys_", "t_", "tb_"] {
        out.push(format!("{prefix}{s}"));
        out.push(format!("{prefix}{s}s"));
    }
    out
}

pub(crate) fn infer_logical_relations(
    tables: &[ErTable],
    physical: &[ErRelation],
) -> Vec<ErRelation> {
    let mut covered: HashSet<(String, String)> = HashSet::new();
    for rel in physical {
        covered.insert((
            rel.from_table.to_ascii_lowercase(),
            rel.from_column.to_ascii_lowercase(),
        ));
    }

    let mut table_by_lower: HashMap<String, &ErTable> = HashMap::new();
    for t in tables {
        table_by_lower.insert(t.name.to_ascii_lowercase(), t);
    }

    let mut inferred = Vec::new();
    for src in tables {
        let src_lower = src.name.to_ascii_lowercase();
        for col in &src.columns {
            let col_lower = col.name.to_ascii_lowercase();
            if covered.contains(&(src_lower.clone(), col_lower.clone())) {
                continue;
            }
            let Some(stem) = col_lower.strip_suffix("_id") else {
                continue;
            };
            if stem.is_empty() {
                continue;
            }

            let target_table = if stem == "parent" {
                Some(src)
            } else {
                singular_candidates(stem)
                    .into_iter()
                    .find_map(|cand| table_by_lower.get(&cand).copied())
            };

            let Some(dst) = target_table else {
                continue;
            };
            if dst.name.eq_ignore_ascii_case(&src.name) && stem != "parent" {
                continue;
            }

            let pk_cols: Vec<&ErColumn> = dst.columns.iter().filter(|c| c.is_primary_key).collect();
            let dst_col = dst
                .columns
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case("id"))
                .or_else(|| (pk_cols.len() == 1).then_some(pk_cols[0]));

            let Some(dst_col) = dst_col else {
                continue;
            };
            let src_fam = column_type_family(&col.data_type);
            let dst_fam = column_type_family(&dst_col.data_type);
            if src_fam != dst_fam && src_fam != "other" && dst_fam != "other" {
                continue;
            }

            let cardinality = if col.is_unique && !col.is_primary_key {
                ErCardinality::OneToOne
            } else {
                ErCardinality::OneToMany
            };

            inferred.push(ErRelation {
                id: format!(
                    "inferred:{}.{}>{}.{}",
                    src.name, col.name, dst.name, dst_col.name
                ),
                from_table: src.name.clone(),
                from_column: col.name.clone(),
                to_table: dst.name.clone(),
                to_column: dst_col.name.clone(),
                kind: ErRelationKind::Inferred,
                cardinality,
                constraint_name: None,
            });
        }
    }

    inferred
}

pub(crate) fn load_er_diagram(
    connection_id: String,
    database: String,
    schema: String,
) -> Result<ErDiagramData, String> {
    let app = state()?;
    block_on_core(async move {
        let effective_schema = if schema.trim().is_empty() {
            database.clone()
        } else {
            schema.clone()
        };

        let raw_tables = list_tables_core(
            &app,
            &connection_id,
            &database,
            &effective_schema,
            None,
            None,
            None,
            None,
            None,
        )
        .await?;

        let table_infos: Vec<_> = raw_tables
            .into_iter()
            .filter(|t| !t.table_type.eq_ignore_ascii_case("VIEW"))
            .collect();

        let batch_fks = list_foreign_keys_for_database_core(
            &app,
            &connection_id,
            &database,
            &effective_schema,
        )
        .await
        .unwrap_or_default();
        let need_per_table_fk = batch_fks.is_empty();

        let semaphore = Arc::new(Semaphore::new(8));
        let mut join_set = JoinSet::new();

        for info in table_infos {
            let app = app.clone();
            let semaphore = semaphore.clone();
            let conn = connection_id.clone();
            let db = database.clone();
            let sch = effective_schema.clone();
            let table_name = info.name.clone();
            let table_comment = info.comment.filter(|c| !c.trim().is_empty());

            join_set.spawn(async move {
                let Ok(_permit) = semaphore.acquire_owned().await else {
                    return None;
                };
                let cols = get_columns_core(&app, &conn, &db, &sch, &table_name)
                    .await
                    .unwrap_or_default();
                let indexes = list_indexes_core(&app, &conn, &db, &sch, &table_name)
                    .await
                    .unwrap_or_default();
                let fks = if need_per_table_fk {
                    list_foreign_keys_core(&app, &conn, &db, &sch, &table_name)
                        .await
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                Some((table_name, table_comment, cols, indexes, fks))
            });
        }

        let mut tables = Vec::new();
        let mut single_unique_cols: HashMap<String, HashSet<String>> = HashMap::new();
        let mut collected_fks = batch_fks;

        while let Some(res) = join_set.join_next().await {
            if let Ok(Some((name, comment, cols, indexes, fks))) = res {
                let mut unique_set: HashSet<String> = HashSet::new();
                for idx in indexes {
                    if idx.is_unique && idx.columns.len() == 1 {
                        unique_set.insert(idx.columns[0].to_ascii_lowercase());
                    }
                }
                single_unique_cols.insert(name.to_ascii_lowercase(), unique_set.clone());

                let er_cols: Vec<ErColumn> = cols
                    .into_iter()
                    .map(|c| {
                        let is_unique = c.is_unique
                            || unique_set.contains(&c.name.to_ascii_lowercase());
                        ErColumn {
                            name: c.name,
                            data_type: c.data_type,
                            comment: c.comment.filter(|s| !s.trim().is_empty()),
                            is_primary_key: c.is_primary_key,
                            is_unique,
                            is_nullable: c.is_nullable,
                        }
                    })
                    .collect();

                if need_per_table_fk && !fks.is_empty() {
                    collected_fks.insert(name.clone(), fks);
                }

                tables.push(ErTable {
                    name,
                    comment,
                    columns: er_cols,
                });
            }
        }

        tables.sort_by(|a, b| a.name.cmp(&b.name));
        let table_names_ci: HashMap<String, String> = tables
            .iter()
            .map(|t| (t.name.to_ascii_lowercase(), t.name.clone()))
            .collect();

        let mut physical = Vec::new();
        let mut fk_seen: HashSet<(String, String, String, String)> = HashSet::new();

        for (src_table, fks) in collected_fks {
            let Some(src_canonical) = table_names_ci
                .get(&src_table.to_ascii_lowercase())
                .cloned()
            else {
                continue;
            };
            for fk in fks {
                let Some(dst_canonical) = table_names_ci
                    .get(&fk.ref_table.to_ascii_lowercase())
                    .cloned()
                else {
                    continue;
                };
                let dedup = (
                    src_canonical.to_ascii_lowercase(),
                    fk.column.to_ascii_lowercase(),
                    dst_canonical.to_ascii_lowercase(),
                    fk.ref_column.to_ascii_lowercase(),
                );
                if !fk_seen.insert(dedup) {
                    continue;
                }

                let is_unique_fk = tables
                    .iter()
                    .find(|t| t.name == src_canonical)
                    .and_then(|t| {
                        t.columns
                            .iter()
                            .find(|c| c.name.eq_ignore_ascii_case(&fk.column))
                    })
                    .is_some_and(|c| c.is_unique && !c.is_primary_key);

                physical.push(ErRelation {
                    id: format!(
                        "fk:{}.{}->{}.{}",
                        src_canonical, fk.column, dst_canonical, fk.ref_column
                    ),
                    from_table: src_canonical.clone(),
                    from_column: fk.column,
                    to_table: dst_canonical,
                    to_column: fk.ref_column,
                    kind: ErRelationKind::ForeignKey,
                    cardinality: if is_unique_fk {
                        ErCardinality::OneToOne
                    } else {
                        ErCardinality::OneToMany
                    },
                    constraint_name: (!fk.name.trim().is_empty()).then_some(fk.name),
                });
            }
        }

        physical.sort_by(|a, b| a.id.cmp(&b.id));
        let mut relations = physical.clone();
        relations.extend(infer_logical_relations(&tables, &physical));

        Ok(ErDiagramData { tables, relations })
    })
}

pub(crate) fn active_relations<'a>(
    relations: &'a [ErRelation],
    show_inferred: bool,
) -> Vec<(usize, &'a ErRelation)> {
    relations
        .iter()
        .enumerate()
        .filter(|(_, r)| show_inferred || r.kind == ErRelationKind::ForeignKey)
        .collect()
}

pub(crate) fn visible_column_indices(
    table: &ErTable,
    relations: &[ErRelation],
    show_inferred: bool,
    expanded: bool,
) -> (Vec<usize>, usize) {
    let total = table.columns.len();
    if expanded || total <= DEFAULT_VISIBLE_COLS {
        return ((0..total).collect(), 0);
    }

    let mut involved_cols: HashSet<String> = HashSet::new();
    for (_, rel) in active_relations(relations, show_inferred) {
        if rel.from_table == table.name {
            involved_cols.insert(rel.from_column.to_ascii_lowercase());
        }
        if rel.to_table == table.name {
            involved_cols.insert(rel.to_column.to_ascii_lowercase());
        }
    }

    let mut picked: Vec<usize> = Vec::with_capacity(DEFAULT_VISIBLE_COLS);
    let mut picked_set: HashSet<usize> = HashSet::new();

    for (idx, col) in table.columns.iter().enumerate() {
        if (col.is_primary_key || involved_cols.contains(&col.name.to_ascii_lowercase()))
            && picked.len() < DEFAULT_VISIBLE_COLS
        {
            picked.push(idx);
            picked_set.insert(idx);
        }
    }
    for idx in 0..total {
        if picked.len() >= DEFAULT_VISIBLE_COLS {
            break;
        }
        if picked_set.insert(idx) {
            picked.push(idx);
        }
    }
    picked.sort_unstable();
    let hidden = total.saturating_sub(picked.len());
    (picked, hidden)
}

pub(crate) fn card_height(
    table: &ErTable,
    visible_indices: &[usize],
    hidden_count: usize,
    expanded: bool,
    show_comments: bool,
) -> f32 {
    let mut h = HEADER_BASE_H;
    if show_comments && table.comment.is_some() {
        h += TABLE_COMMENT_H;
    }
    for &idx in visible_indices {
        if let Some(col) = table.columns.get(idx) {
            h += COL_BASE_H;
            if show_comments && col.comment.is_some() {
                h += COL_COMMENT_H;
            }
        }
    }
    if hidden_count > 0 || (expanded && table.columns.len() > DEFAULT_VISIBLE_COLS) {
        h += FOLD_BAR_H;
    }
    h
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn column_anchor_y(
    table: &ErTable,
    col_name: &str,
    card_y: f32,
    visible_indices: &[usize],
    hidden_count: usize,
    expanded: bool,
    show_comments: bool,
) -> f32 {
    let mut y = card_y + HEADER_BASE_H;
    if show_comments && table.comment.is_some() {
        y += TABLE_COMMENT_H;
    }
    for &idx in visible_indices {
        if let Some(col) = table.columns.get(idx) {
            let row_h = COL_BASE_H
                + if show_comments && col.comment.is_some() {
                    COL_COMMENT_H
                } else {
                    0.0
                };
            if col.name.eq_ignore_ascii_case(col_name) {
                return y + row_h * 0.5;
            }
            y += row_h;
        }
    }
    if hidden_count > 0 || (expanded && table.columns.len() > DEFAULT_VISIBLE_COLS) {
        return y + FOLD_BAR_H * 0.5;
    }
    card_y + HEADER_BASE_H * 0.5
}

pub(crate) fn compute_auto_layout(
    data: &ErDiagramData,
    expanded: &HashSet<String>,
    show_inferred: bool,
    show_comments: bool,
) -> HashMap<String, ErCardLayout> {
    const GAP_X: f32 = 96.0;
    const GAP_Y: f32 = 72.0;

    let mut heights: HashMap<String, f32> = HashMap::new();
    for t in &data.tables {
        let is_exp = expanded.contains(&t.name);
        let (vis, hidden) = visible_column_indices(t, &data.relations, show_inferred, is_exp);
        heights.insert(
            t.name.clone(),
            card_height(t, &vis, hidden, is_exp, show_comments),
        );
    }

    let mut adj: HashMap<String, Vec<String>> = HashMap::new();
    let mut in_deg: HashMap<String, usize> = HashMap::new();
    for t in &data.tables {
        adj.entry(t.name.clone()).or_default();
        in_deg.insert(t.name.clone(), 0);
    }
    for (_, rel) in active_relations(&data.relations, show_inferred) {
        if rel.from_table == rel.to_table {
            continue;
        }
        adj.entry(rel.to_table.clone())
            .or_default()
            .push(rel.from_table.clone());
        adj.entry(rel.from_table.clone())
            .or_default()
            .push(rel.to_table.clone());
        *in_deg.entry(rel.to_table.clone()).or_insert(0) += 1;
    }

    let mut visited: HashSet<String> = HashSet::new();
    let mut components: Vec<Vec<String>> = Vec::new();
    let mut isolated: Vec<String> = Vec::new();

    for t in &data.tables {
        if visited.contains(&t.name) {
            continue;
        }
        if adj.get(&t.name).is_none_or(|n| n.is_empty()) {
            visited.insert(t.name.clone());
            isolated.push(t.name.clone());
            continue;
        }
        let mut comp = Vec::new();
        let mut queue = VecDeque::new();
        queue.push_back(t.name.clone());
        visited.insert(t.name.clone());
        while let Some(cur) = queue.pop_front() {
            comp.push(cur.clone());
            if let Some(neighbors) = adj.get(&cur) {
                for next in neighbors {
                    if visited.insert(next.clone()) {
                        queue.push_back(next.clone());
                    }
                }
            }
        }
        components.push(comp);
    }

    components.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a[0].cmp(&b[0])));

    let mut layouts: HashMap<String, ErCardLayout> = HashMap::new();
    let mut cursor_y = 40.0_f32;

    for comp in components {
        let mut root = comp[0].clone();
        let mut best_deg = 0;
        for name in &comp {
            let deg = *in_deg.get(name).unwrap_or(&0);
            if deg > best_deg {
                best_deg = deg;
                root = name.clone();
            }
        }

        let mut layer_of: HashMap<String, usize> = HashMap::new();
        let mut q = VecDeque::new();
        layer_of.insert(root.clone(), 0);
        q.push_back(root);
        while let Some(cur) = q.pop_front() {
            let d = layer_of[&cur];
            if let Some(neighbors) = adj.get(&cur) {
                for n in neighbors {
                    if !layer_of.contains_key(n) {
                        layer_of.insert(n.clone(), d + 1);
                        q.push_back(n.clone());
                    }
                }
            }
        }

        let max_layer = layer_of.values().copied().max().unwrap_or(0);
        let mut layers: Vec<Vec<String>> = vec![Vec::new(); max_layer + 1];
        for name in &comp {
            let l = *layer_of.get(name).unwrap_or(&0);
            layers[l].push(name.clone());
        }

        // Barycenter sort within layers after layer 0
        for l in 1..layers.len() {
            let prev_pos: HashMap<String, usize> = layers[l - 1]
                .iter()
                .enumerate()
                .map(|(idx, s)| (s.clone(), idx))
                .collect();
            layers[l].sort_by(|a, b| {
                let score = |name: &str| -> f32 {
                    let mut sum = 0.0;
                    let mut cnt = 0.0;
                    if let Some(neighbors) = adj.get(name) {
                        for n in neighbors {
                            if let Some(&pos) = prev_pos.get(n.as_str()) {
                                sum += pos as f32;
                                cnt += 1.0;
                            }
                        }
                    }
                    if cnt > 0.0 {
                        sum / cnt
                    } else {
                        999.0
                    }
                };
                score(a)
                    .partial_cmp(&score(b))
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.cmp(b))
            });
        }

        let mut comp_bottom = cursor_y;
        let mut col_x = 40.0_f32;
        for layer in layers {
            let mut y = cursor_y;
            for name in layer {
                let h = *heights.get(&name).unwrap_or(&180.0);
                layouts.insert(
                    name.clone(),
                    ErCardLayout {
                        x: col_x,
                        y,
                        width: CARD_WIDTH,
                        expanded: expanded.contains(&name),
                    },
                );
                y += h + GAP_Y;
                comp_bottom = comp_bottom.max(y);
            }
            col_x += CARD_WIDTH + GAP_X;
        }
        cursor_y = comp_bottom;
    }

    if !isolated.is_empty() {
        let cols_per_row = 4usize;
        let mut row_x = 40.0_f32;
        let mut row_y = cursor_y;
        let mut max_row_h = 0.0_f32;
        for (idx, name) in isolated.into_iter().enumerate() {
            if idx > 0 && idx % cols_per_row == 0 {
                row_x = 40.0;
                row_y += max_row_h + GAP_Y;
                max_row_h = 0.0;
            }
            let h = *heights.get(&name).unwrap_or(&180.0);
            layouts.insert(
                name.clone(),
                ErCardLayout {
                    x: row_x,
                    y: row_y,
                    width: CARD_WIDTH,
                    expanded: expanded.contains(&name),
                },
            );
            row_x += CARD_WIDTH + GAP_X;
            max_row_h = max_row_h.max(h);
        }
    }

    layouts
}

pub(crate) fn route_edges(
    data: &ErDiagramData,
    layouts: &HashMap<String, ErCardLayout>,
    show_inferred: bool,
    show_comments: bool,
) -> Vec<ErRoutedEdge> {
    let table_map: HashMap<&str, &ErTable> = data
        .tables
        .iter()
        .map(|t| (t.name.as_str(), t))
        .collect();

    let mut card_boxes: Vec<(&str, f32, f32, f32, f32)> = Vec::new();
    let mut table_vis: HashMap<&str, (Vec<usize>, usize, bool)> = HashMap::new();

    for t in &data.tables {
        if let Some(layout) = layouts.get(&t.name) {
            let (vis, hidden) =
                visible_column_indices(t, &data.relations, show_inferred, layout.expanded);
            let h = card_height(t, &vis, hidden, layout.expanded, show_comments);
            card_boxes.push((t.name.as_str(), layout.x, layout.y, layout.width, h));
            table_vis.insert(t.name.as_str(), (vis, hidden, layout.expanded));
        }
    }

    let mut side_slots: HashMap<(String, bool), usize> = HashMap::new();
    let mut routed = Vec::new();

    for (rel_idx, rel) in active_relations(&data.relations, show_inferred) {
        let (Some(src_layout), Some(dst_layout)) = (
            layouts.get(&rel.from_table),
            layouts.get(&rel.to_table),
        ) else {
            continue;
        };
        let (Some(src_table), Some(dst_table)) = (
            table_map.get(rel.from_table.as_str()),
            table_map.get(rel.to_table.as_str()),
        ) else {
            continue;
        };
        let (src_vis, src_hidden, src_exp) = table_vis
            .get(rel.from_table.as_str())
            .cloned()
            .unwrap_or_default();
        let (dst_vis, dst_hidden, dst_exp) = table_vis
            .get(rel.to_table.as_str())
            .cloned()
            .unwrap_or_default();

        let from_y = column_anchor_y(
            src_table,
            &rel.from_column,
            src_layout.y,
            &src_vis,
            src_hidden,
            src_exp,
            show_comments,
        );
        let to_y = column_anchor_y(
            dst_table,
            &rel.to_column,
            dst_layout.y,
            &dst_vis,
            dst_hidden,
            dst_exp,
            show_comments,
        );

        let from_label = match rel.cardinality {
            ErCardinality::OneToOne => "1",
            ErCardinality::OneToMany => "N",
        };
        let to_label = "1";

        if rel.from_table == rel.to_table {
            // Self-referencing loop on the right edge
            let slot = {
                let e = side_slots.entry((rel.from_table.clone(), true)).or_insert(0);
                let v = *e;
                *e += 1;
                v
            };
            let right_x = src_layout.x + src_layout.width;
            let loop_x = right_x + 28.0 + (slot % 4) as f32 * 12.0;
            let target_y = if (from_y - to_y).abs() < 8.0 {
                to_y + 18.0
            } else {
                to_y
            };
            let points = vec![
                (right_x, from_y),
                (loop_x, from_y),
                (loop_x, target_y),
                (right_x, target_y),
            ];
            routed.push(ErRoutedEdge {
                relation_index: rel_idx,
                from_table: rel.from_table.clone(),
                to_table: rel.to_table.clone(),
                points,
                from_label,
                to_label,
                from_badge: (right_x + 12.0, from_y),
                to_badge: (right_x + 12.0, target_y),
                kind: rel.kind,
            });
            continue;
        }

        let src_cx = src_layout.x + src_layout.width * 0.5;
        let dst_cx = dst_layout.x + dst_layout.width * 0.5;
        let dx = dst_cx - src_cx;

        // Exit/entry sides
        let (exit_right, enter_right) = if dx.abs() < 80.0 {
            (true, true)
        } else if dx > 0.0 {
            (true, false)
        } else {
            (false, true)
        };

        let src_slot = {
            let e = side_slots
                .entry((rel.from_table.clone(), exit_right))
                .or_insert(0);
            let v = *e;
            *e += 1;
            v
        };
        let dst_slot = {
            let e = side_slots
                .entry((rel.to_table.clone(), enter_right))
                .or_insert(0);
            let v = *e;
            *e += 1;
            v
        };

        let stub_src = 20.0 + (src_slot % 6) as f32 * 10.0;
        let stub_dst = 20.0 + (dst_slot % 6) as f32 * 10.0;

        let start_x = if exit_right {
            src_layout.x + src_layout.width
        } else {
            src_layout.x
        };
        let end_x = if enter_right {
            dst_layout.x + dst_layout.width
        } else {
            dst_layout.x
        };

        let p1_x = if exit_right {
            start_x + stub_src
        } else {
            start_x - stub_src
        };
        let p2_x = if enter_right {
            end_x + stub_dst
        } else {
            end_x - stub_dst
        };

        let mut mid_x = if exit_right == enter_right {
            if exit_right {
                p1_x.max(p2_x)
            } else {
                p1_x.min(p2_x)
            }
        } else {
            (p1_x + p2_x) * 0.5
        };

        // Nudge vertical corridor out of any intermediate card's horizontal span
        let min_y = from_y.min(to_y);
        let max_y = from_y.max(to_y);
        for (name, bx, by, bw, bh) in &card_boxes {
            if *name == rel.from_table || *name == rel.to_table {
                continue;
            }
            let y_overlaps = max_y > *by - 6.0 && min_y < *by + *bh + 6.0;
            let x_inside = mid_x > *bx - 8.0 && mid_x < *bx + *bw + 8.0;
            if y_overlaps && x_inside {
                let left_dist = (mid_x - (*bx - 16.0)).abs();
                let right_dist = ((*bx + *bw + 16.0) - mid_x).abs();
                mid_x = if left_dist < right_dist {
                    *bx - 16.0
                } else {
                    *bx + *bw + 16.0
                };
            }
        }

        let mut points = Vec::new();
        points.push((start_x, from_y));
        if (from_y - to_y).abs() < 1.0 && exit_right != enter_right {
            points.push((end_x, to_y));
        } else {
            points.push((mid_x, from_y));
            points.push((mid_x, to_y));
            points.push((end_x, to_y));
        }

        let from_badge = (
            start_x + if exit_right { 12.0 } else { -12.0 },
            from_y,
        );
        let to_badge = (
            end_x + if enter_right { 12.0 } else { -12.0 },
            to_y,
        );

        routed.push(ErRoutedEdge {
            relation_index: rel_idx,
            from_table: rel.from_table.clone(),
            to_table: rel.to_table.clone(),
            points,
            from_label,
            to_label,
            from_badge,
            to_badge,
            kind: rel.kind,
        });
    }

    routed
}

fn layout_file_path(connection_id: &str, database: &str, schema: &str) -> PathBuf {
    let raw = format!("{connection_id}_{database}_{schema}");
    let safe: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    data_dir().join("er_layouts").join(format!("{safe}.json"))
}

pub(crate) fn load_saved_layout(
    connection_id: &str,
    database: &str,
    schema: &str,
) -> Option<PersistedErLayout> {
    let path = layout_file_path(connection_id, database, schema);
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

pub(crate) fn save_layout(
    connection_id: &str,
    database: &str,
    schema: &str,
    layout: &PersistedErLayout,
) -> Result<(), String> {
    let path = layout_file_path(connection_id, database, schema);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(layout).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(crate) fn export_svg(
    data: &ErDiagramData,
    layouts: &HashMap<String, ErCardLayout>,
    routed_edges: &[ErRoutedEdge],
    show_inferred: bool,
    show_comments: bool,
    is_dark: bool,
) -> String {
    let mut min_x = 0.0_f32;
    let mut min_y = 0.0_f32;
    let mut max_x = 900.0_f32;
    let mut max_y = 600.0_f32;

    for t in &data.tables {
        if let Some(layout) = layouts.get(&t.name) {
            let (vis, hidden) =
                visible_column_indices(t, &data.relations, show_inferred, layout.expanded);
            let h = card_height(t, &vis, hidden, layout.expanded, show_comments);
            min_x = min_x.min(layout.x - 40.0);
            min_y = min_y.min(layout.y - 40.0);
            max_x = max_x.max(layout.x + layout.width + 60.0);
            max_y = max_y.max(layout.y + h + 60.0);
        }
    }

    let bg = if is_dark { "#16181d" } else { "#f6f7f9" };
    let dot = if is_dark { "#2a2e38" } else { "#d8dce4" };
    let card_bg = if is_dark { "#1f232b" } else { "#ffffff" };
    let header_bg = if is_dark { "#262b35" } else { "#f0f2f6" };
    let border = if is_dark { "#353b48" } else { "#d0d7de" };
    let fg = if is_dark { "#e6edf3" } else { "#1f2328" };
    let muted = if is_dark { "#8b949e" } else { "#656d76" };
    let accent = "#3b82f6";
    let pk_color = "#eab308";

    let w = (max_x - min_x).max(400.0);
    let h = (max_y - min_y).max(300.0);
    let mut svg = String::new();
    svg.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{min_x} {min_y} {w} {h}\" width=\"{w}\" height=\"{h}\" style=\"font-family: -apple-system, BlinkMacSystemFont, 'SF Mono', monospace;\">\n"
    ));
    svg.push_str(&format!(
        "  <defs>\n    <pattern id=\"dots\" width=\"20\" height=\"20\" patternUnits=\"userSpaceOnUse\">\n      <circle cx=\"2\" cy=\"2\" r=\"1\" fill=\"{dot}\"/>\n    </pattern>\n  </defs>\n"
    ));
    svg.push_str(&format!(
        "  <rect x=\"{min_x}\" y=\"{min_y}\" width=\"{w}\" height=\"{h}\" fill=\"{bg}\"/>\n"
    ));
    svg.push_str(&format!(
        "  <rect x=\"{min_x}\" y=\"{min_y}\" width=\"{w}\" height=\"{h}\" fill=\"url(#dots)\"/>\n"
    ));

    for edge in routed_edges {
        if edge.points.len() < 2 {
            continue;
        }
        let pts = edge
            .points
            .iter()
            .map(|(x, y)| format!("{x:.1},{y:.1}"))
            .collect::<Vec<_>>()
            .join(" ");
        let (stroke, dash) = match edge.kind {
            ErRelationKind::ForeignKey => (accent, ""),
            ErRelationKind::Inferred => (muted, " stroke-dasharray=\"5 4\""),
        };
        svg.push_str(&format!(
            "  <polyline points=\"{pts}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"1.5\"{dash}/>\n"
        ));
        for (badge, pos) in [(edge.from_label, edge.from_badge), (edge.to_label, edge.to_badge)] {
            svg.push_str(&format!(
                "  <rect x=\"{:.1}\" y=\"{:.1}\" width=\"14\" height=\"14\" rx=\"3\" fill=\"{card_bg}\" stroke=\"{border}\"/>\n",
                pos.0 - 7.0,
                pos.1 - 7.0
            ));
            svg.push_str(&format!(
                "  <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"9\" fill=\"{fg}\" text-anchor=\"middle\">{badge}</text>\n",
                pos.0,
                pos.1 + 3.0
            ));
        }
    }

    for t in &data.tables {
        let Some(layout) = layouts.get(&t.name) else {
            continue;
        };
        let (vis, hidden) =
            visible_column_indices(t, &data.relations, show_inferred, layout.expanded);
        let ch = card_height(t, &vis, hidden, layout.expanded, show_comments);
        let x = layout.x;
        let y = layout.y;
        let cw = layout.width;

        svg.push_str(&format!(
            "  <rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{cw:.1}\" height=\"{ch:.1}\" rx=\"6\" fill=\"{card_bg}\" stroke=\"{border}\"/>\n"
        ));
        let hh = HEADER_BASE_H
            + if show_comments && t.comment.is_some() {
                TABLE_COMMENT_H
            } else {
                0.0
            };
        svg.push_str(&format!(
            "  <rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{cw:.1}\" height=\"{hh:.1}\" rx=\"6\" fill=\"{header_bg}\"/>\n"
        ));
        svg.push_str(&format!(
            "  <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"12\" font-weight=\"600\" fill=\"{fg}\">{}</text>\n",
            x + 12.0,
            y + 22.0,
            xml_escape(&t.name)
        ));
        svg.push_str(&format!(
            "  <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"10\" fill=\"{muted}\" text-anchor=\"end\">{}</text>\n",
            x + cw - 12.0,
            y + 22.0,
            t.columns.len()
        ));
        if show_comments {
            if let Some(c) = &t.comment {
                svg.push_str(&format!(
                    "  <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"10\" fill=\"{muted}\">{}</text>\n",
                    x + 12.0,
                    y + 39.0,
                    xml_escape(c)
                ));
            }
        }

        let mut ry = y + hh;
        for idx in vis {
            let Some(col) = t.columns.get(idx) else {
                continue;
            };
            let name_x = x + if col.is_primary_key { 24.0 } else { 12.0 };
            if col.is_primary_key {
                svg.push_str(&format!(
                    "  <circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"3\" fill=\"{pk_color}\"/>\n",
                    x + 14.0,
                    ry + 14.0
                ));
            }
            svg.push_str(&format!(
                "  <text x=\"{name_x:.1}\" y=\"{:.1}\" font-size=\"11\" fill=\"{fg}\">{}</text>\n",
                ry + 17.0,
                xml_escape(&col.name)
            ));
            svg.push_str(&format!(
                "  <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"10\" fill=\"{muted}\" text-anchor=\"end\">{}</text>\n",
                x + cw - 12.0,
                ry + 17.0,
                xml_escape(&col.data_type)
            ));
            if show_comments {
                if let Some(cc) = &col.comment {
                    svg.push_str(&format!(
                        "  <text x=\"{name_x:.1}\" y=\"{:.1}\" font-size=\"9\" fill=\"{muted}\">{}</text>\n",
                        ry + 31.0,
                        xml_escape(cc)
                    ));
                }
            }
            ry += COL_BASE_H
                + if show_comments && col.comment.is_some() {
                    COL_COMMENT_H
                } else {
                    0.0
                };
        }
    }

    svg.push_str("</svg>\n");
    svg
}

pub(crate) fn export_mermaid(data: &ErDiagramData, show_inferred: bool) -> String {
    let mut out = String::from("erDiagram\n");
    for (_, rel) in active_relations(&data.relations, show_inferred) {
        let connector = match (rel.kind, rel.cardinality) {
            (ErRelationKind::ForeignKey, ErCardinality::OneToOne) => "||--||",
            (ErRelationKind::ForeignKey, ErCardinality::OneToMany) => "||--o{",
            (ErRelationKind::Inferred, ErCardinality::OneToOne) => "||..||",
            (ErRelationKind::Inferred, ErCardinality::OneToMany) => "||..o{",
        };
        let label = format!("{} -> {}", rel.to_column, rel.from_column);
        out.push_str(&format!(
            "    {} {} {} : \"{}\"\n",
            rel.to_table, connector, rel.from_table, label
        ));
    }
    for t in &data.tables {
        out.push_str(&format!("    {} {{\n", t.name));
        for col in &t.columns {
            let safe_type: String = col
                .data_type
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
                .collect();
            let pk = if col.is_primary_key { " PK" } else { "" };
            let comment = col
                .comment
                .as_deref()
                .map(|c| format!(" \"{}\"", c.replace('"', "'")))
                .unwrap_or_default();
            out.push_str(&format!(
                "        {} {}{}{}\n",
                if safe_type.is_empty() { "any" } else { &safe_type },
                col.name,
                pk,
                comment
            ));
        }
        out.push_str("    }\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_data() -> ErDiagramData {
        let users = ErTable {
            name: "users".into(),
            comment: Some("用户表".into()),
            columns: vec![
                ErColumn {
                    name: "id".into(),
                    data_type: "bigint".into(),
                    comment: Some("主键".into()),
                    is_primary_key: true,
                    is_unique: true,
                    is_nullable: false,
                },
                ErColumn {
                    name: "name".into(),
                    data_type: "varchar(64)".into(),
                    comment: None,
                    is_primary_key: false,
                    is_unique: false,
                    is_nullable: false,
                },
            ],
        };
        let api_keys = ErTable {
            name: "api_keys".into(),
            comment: None,
            columns: vec![
                ErColumn {
                    name: "id".into(),
                    data_type: "int".into(),
                    comment: None,
                    is_primary_key: true,
                    is_unique: true,
                    is_nullable: false,
                },
                ErColumn {
                    name: "user_id".into(),
                    data_type: "bigint".into(),
                    comment: None,
                    is_primary_key: false,
                    is_unique: false,
                    is_nullable: false,
                },
            ],
        };
        let key_usage = ErTable {
            name: "key_usage".into(),
            comment: None,
            columns: vec![
                ErColumn {
                    name: "id".into(),
                    data_type: "bigint".into(),
                    comment: None,
                    is_primary_key: true,
                    is_unique: true,
                    is_nullable: false,
                },
                ErColumn {
                    name: "api_key_id".into(),
                    data_type: "int".into(),
                    comment: None,
                    is_primary_key: false,
                    is_unique: false,
                    is_nullable: false,
                },
            ],
        };
        let fk = ErRelation {
            id: "fk:api_keys.user_id->users.id".into(),
            from_table: "api_keys".into(),
            from_column: "user_id".into(),
            to_table: "users".into(),
            to_column: "id".into(),
            kind: ErRelationKind::ForeignKey,
            cardinality: ErCardinality::OneToMany,
            constraint_name: Some("fk_keys_user".into()),
        };
        let tables = vec![users, api_keys, key_usage];
        let mut relations = vec![fk.clone()];
        relations.extend(infer_logical_relations(&tables, &[fk]));
        ErDiagramData { tables, relations }
    }

    #[test]
    fn infers_logical_relations_without_duplicating_physical_fks() {
        let data = sample_data();
        assert_eq!(data.relations.len(), 2);
        assert!(data
            .relations
            .iter()
            .any(|r| r.kind == ErRelationKind::ForeignKey && r.from_table == "api_keys"));
        assert!(data.relations.iter().any(|r| {
            r.kind == ErRelationKind::Inferred
                && r.from_table == "key_usage"
                && r.from_column == "api_key_id"
                && r.to_table == "api_keys"
        }));
    }

    #[test]
    fn auto_layout_has_no_overlapping_cards_and_edges_are_orthogonal() {
        let data = sample_data();
        let expanded = HashSet::new();
        let layouts = compute_auto_layout(&data, &expanded, true, true);
        assert_eq!(layouts.len(), data.tables.len());

        let mut boxes = Vec::new();
        for t in &data.tables {
            let l = &layouts[&t.name];
            let (vis, hidden) = visible_column_indices(t, &data.relations, true, false);
            let h = card_height(t, &vis, hidden, false, true);
            boxes.push((l.x, l.y, l.width, h));
        }
        for i in 0..boxes.len() {
            for j in (i + 1)..boxes.len() {
                let (ax, ay, aw, ah) = boxes[i];
                let (bx, by, bw, bh) = boxes[j];
                let overlap = ax < bx + bw && ax + aw > bx && ay < by + bh && ay + ah > by;
                assert!(!overlap, "cards {i} and {j} overlapped: {boxes:?}");
            }
        }

        let edges = route_edges(&data, &layouts, true, true);
        assert_eq!(edges.len(), 2);
        for edge in &edges {
            for w in edge.points.windows(2) {
                let (x1, y1) = w[0];
                let (x2, y2) = w[1];
                assert!(
                    (x1 - x2).abs() < 0.01 || (y1 - y2).abs() < 0.01,
                    "non-orthogonal segment: {:?}",
                    w
                );
            }
        }
    }

    #[test]
    fn exports_valid_svg_and_mermaid() {
        let data = sample_data();
        let expanded = HashSet::new();
        let layouts = compute_auto_layout(&data, &expanded, true, true);
        let edges = route_edges(&data, &layouts, true, true);
        let svg = export_svg(&data, &layouts, &edges, true, true, false);
        assert!(svg.starts_with("<svg "));
        assert!(svg.contains("api_keys"));
        assert!(svg.contains("<polyline"));

        let mmd = export_mermaid(&data, true);
        assert!(mmd.starts_with("erDiagram\n"));
        assert!(mmd.contains("users ||--o{ api_keys"));
        assert!(mmd.contains("api_keys ||..o{ key_usage"));
    }
}
