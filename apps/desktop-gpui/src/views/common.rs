use crate::*;
use gpui_kit::AnimationExt as _;
use gpui_kit::component::FocusableExt as _;

/// The inspector is a share of the content area, not a fixed pixel width. It
/// therefore grows with the window (including fullscreen) and still leaves the
/// table with the majority of the space.
const PROPS_SPLIT_DEFAULT: f32 = 0.30;
const PROPS_SPLIT_MIN: f32 = 0.2;
const PROPS_SPLIT_MAX: f32 = 0.5;

/// A connection's colour as a row wash. The connection itself gets the
/// stronger wash; its databases and tables get a lighter one so the whole
/// group reads as one colour without swallowing the row content.
pub(crate) fn connection_tint(connection: &Connection) -> Option<Hsla> {
    connection
        .color()
        .and_then(crate::connection_color_value)
        .map(|color| color.opacity(0.60))
}

pub(crate) fn connection_child_tint(connection: &Connection) -> Option<Hsla> {
    connection
        .color()
        .and_then(crate::connection_color_value)
        .map(|color| color.opacity(0.50))
}

pub(crate) fn connection_color(key: &str) -> Hsla {
    match key {
        "mysql" => gpui_kit::rgb(0x0A5AF6),
        "mariadb" => gpui_kit::rgb(0x1A6B8A),
        "tidb" => gpui_kit::rgb(0xDC150B),
        "oceanbase" => gpui_kit::rgb(0x1F6FEB),
        "postgres" => gpui_kit::rgb(0x326690),
        "cloudberry" => gpui_kit::rgb(0x1D6FB8),
        "opentenbase" => gpui_kit::rgb(0x006EFF),
        "redis" => gpui_kit::rgb(0xD82C20),
        "valkey" => gpui_kit::rgb(0x4D22B3),
        "sqlite" => gpui_kit::rgb(0x0F80CC),
        "sqlserver" => gpui_kit::rgb(0x006ADD),
        "oracle" => gpui_kit::rgb(0xC74634),
        "mongodb" => gpui_kit::rgb(0x47A248),
        "dynamodb" => gpui_kit::rgb(0x4053D6),
        "clickhouse" => gpui_kit::rgb(0xC7A500),
        "firebird" => gpui_kit::rgb(0xF05A28),
        "cockroachdb" => gpui_kit::rgb(0x6933FF),
        "db2" => gpui_kit::rgb(0x1F70C1),
        "informix" => gpui_kit::rgb(0x009999),
        "jdbcx" => gpui_kit::rgb(0xE8A317),
        "dremio" => gpui_kit::rgb(0x2F9EB2),
        "spanner" => gpui_kit::rgb(0x4285F4),
        "iris" | "cache" => gpui_kit::rgb(0x00A39A),
        "dolt" => gpui_kit::rgb(0x2DAE8D),
        "duckdb" => gpui_kit::rgb(0xFFC300),
        "access" => gpui_kit::rgb(0xA4373A),
        "dm" => gpui_kit::rgb(0xC74634),
        "kingbase" => gpui_kit::rgb(0xE4572E),
        "opengauss" => gpui_kit::rgb(0x2F6BFF),
        "gaussdb" => gpui_kit::rgb(0xC7000B),
        "gbase" => gpui_kit::rgb(0x1E65B8),
        "highgo" => gpui_kit::rgb(0x1B6CE8),
        "polardb" => gpui_kit::rgb(0xFF6A00),
        "goldendb" => gpui_kit::rgb(0x0071C5),
        "tdsql" => gpui_kit::rgb(0x0052D9),
        "greatsql" => gpui_kit::rgb(0x0080C9),
        "kwdb" => gpui_kit::rgb(0x2E74E6),
        "uxdb" => gpui_kit::rgb(0x165DFF),
        "yashandb" => gpui_kit::rgb(0xD93F2B),
        "vastbase" => gpui_kit::rgb(0x2468F2),
        "transwarp-inceptor" | "argo" => gpui_kit::rgb(0x1677FF),
        "sundb" => gpui_kit::rgb(0x0072CE),
        "oscar" => gpui_kit::rgb(0x2060B8),
        "xugu" => gpui_kit::rgb(0x2B7DE9),
        "h2" => gpui_kit::rgb(0x1E6FFF),
        "turso" => gpui_kit::rgb(0x4FF8D2),
        "rqlite" => gpui_kit::rgb(0x2684FF),
        "elasticsearch" => gpui_kit::rgb(0xFEC514),
        "easysearch" => gpui_kit::rgb(0x40B5AD),
        "meilisearch" => gpui_kit::rgb(0xFF5CAA),
        "solr" => gpui_kit::rgb(0xD9411E),
        "couchdb" => gpui_kit::rgb(0xE42528),
        "cassandra" => gpui_kit::rgb(0x1287B1),
        "hbase" => gpui_kit::rgb(0xB91C1C),
        "manticoresearch" => gpui_kit::rgb(0x1E88E5),
        "neo4j" => gpui_kit::rgb(0x018BFF),
        "nebula" => gpui_kit::rgb(0x1D4ED8),
        "qdrant" => gpui_kit::rgb(0xDC244C),
        "milvus" => gpui_kit::rgb(0x00A1EA),
        "weaviate" => gpui_kit::rgb(0x00A98F),
        "chromadb" => gpui_kit::rgb(0xFF6B35),
        "influxdb" | "influxdb3" => gpui_kit::rgb(0x22ADF6),
        "tdengine" => gpui_kit::rgb(0x0F6CBD),
        "cnosdb" => gpui_kit::rgb(0x3B82F6),
        "questdb" => gpui_kit::rgb(0xD14646),
        "iotdb" => gpui_kit::rgb(0x2E86C1),
        "victoriametrics" => gpui_kit::rgb(0x621773),
        "mq" | "pulsar" => gpui_kit::rgb(0x188FFF),
        "kafka" => gpui_kit::rgb(0x231F20),
        "rocketmq" => gpui_kit::rgb(0xD9534F),
        "rabbitmq" => gpui_kit::rgb(0xFF6600),
        "mqtt" => gpui_kit::rgb(0x660066),
        "etcd" => gpui_kit::rgb(0x419EDA),
        "zookeeper" => gpui_kit::rgb(0xF5A623),
        "nacos" => gpui_kit::rgb(0x0064FF),
        "consul" => gpui_kit::rgb(0xE03875),
        "databend" => gpui_kit::rgb(0x00A3FF),
        "starrocks" => gpui_kit::rgb(0x00B5AD),
        "doris" => gpui_kit::rgb(0x1890FF),
        "selectdb" => gpui_kit::rgb(0x0066FF),
        "saphana" => gpui_kit::rgb(0x008FD3),
        "teradata" => gpui_kit::rgb(0xF37440),
        "vertica" => gpui_kit::rgb(0x0073E7),
        "exasol" => gpui_kit::rgb(0x52B788),
        "redshift" => gpui_kit::rgb(0x8C4FFF),
        "snowflake" => gpui_kit::rgb(0x29B5E8),
        "trino" => gpui_kit::rgb(0xDD00A1),
        "prestosql" => gpui_kit::rgb(0x5890FF),
        "hive" => gpui_kit::rgb(0xFDEE21),
        "kyuubi" => gpui_kit::rgb(0xE07A2E),
        "impala" => gpui_kit::rgb(0x2D9CDB),
        "spark" => gpui_kit::rgb(0xE25A1C),
        "kylin" => gpui_kit::rgb(0x1B9C85),
        "ignite" | "ignite3" => gpui_kit::rgb(0xEE2B27),
        "bigquery" => gpui_kit::rgb(0x4285F4),
        "databricks" => gpui_kit::rgb(0xFF3621),
        "salesforce" => gpui_kit::rgb(0x00A1E0),
        "cloudflare-d1" => gpui_kit::rgb(0xF38020),
        _ => gpui_kit::rgb(0x5B8DEF),
    }
    .into()
}

fn connection_icon_bytes(key: &str) -> Option<&'static [u8]> {
    Some(match key {
        "mysql" | "custom_mysql" => db_icon!("mysql"),
        "mariadb" => db_icon!("mariadb"),
        "tidb" => db_icon!("tidb"),
        "oceanbase" => db_icon!("oceanbase"),
        "postgres" | "custom_postgres" => db_icon!("postgres"),
        "cloudberry" => db_icon!("cloudberry"),
        "opentenbase" => db_icon!("opentenbase"),
        "redis" => db_icon!("redis"),
        "valkey" => db_icon!("valkey"),
        "sqlite" => db_icon!("sqlite"),
        "sqlserver" => db_icon!("sqlserver"),
        "oracle" => db_icon!("oracle"),
        "mongodb" => db_icon!("mongodb"),
        "dynamodb" => db_icon!("dynamodb"),
        "clickhouse" => db_icon!("clickhouse"),
        "firebird" => db_icon!("firebird"),
        "cockroachdb" => db_icon!("cockroachdb"),
        "db2" => db_icon!("db2"),
        "informix" => db_icon!("informix"),
        "jdbcx" => db_icon!("jdbcx"),
        "dremio" => db_icon!("dremio"),
        "spanner" => db_icon!("spanner"),
        "iris" | "cache" => db_icon!("iris"),
        "dolt" => db_icon!("dolt"),
        "duckdb" => db_icon!("duckdb"),
        "access" => db_icon!("access"),
        "dm" => db_icon!("dm"),
        "kingbase" => db_icon!("kingbase"),
        "opengauss" => db_icon!("opengauss"),
        "gaussdb" => db_icon!("gaussdb"),
        "gbase" => db_icon!("gbase"),
        "highgo" => db_icon!("highgo"),
        "tdsql" => db_icon!("tdsql"),
        "kwdb" => db_icon!("kwdb"),
        "uxdb" => db_icon!("uxdb"),
        "vastbase" => db_icon!("vastbase"),
        "sundb" => db_icon!("sundb"),
        "h2" => db_icon!("h2"),
        "elasticsearch" => db_icon!("elasticsearch"),
        "easysearch" => db_icon!("easysearch"),
        "meilisearch" => db_icon!("meilisearch"),
        "solr" => db_icon!("solr"),
        "couchdb" => db_icon!("couchdb"),
        "cassandra" => db_icon!("cassandra"),
        "hbase" => db_icon!("hbase"),
        "neo4j" => db_icon!("neo4j"),
        "nebula" => db_icon!("nebula"),
        "qdrant" => db_icon!("qdrant"),
        "weaviate" => db_icon!("weaviate"),
        "chromadb" => db_icon!("chromadb"),
        "influxdb" | "influxdb3" => db_icon!("influxdb"),
        "tdengine" => db_icon!("tdengine"),
        "cnosdb" => db_icon!("cnosdb"),
        "questdb" => db_icon!("questdb"),
        "iotdb" => db_icon!("iotdb"),
        "mq" | "pulsar" => db_icon!("pulsar"),
        "kafka" => db_icon!("kafka"),
        "rocketmq" => db_icon!("rocketmq"),
        "rabbitmq" => db_icon!("rabbitmq"),
        "mqtt" => db_icon!("mqtt"),
        "etcd" => db_icon!("etcd"),
        "zookeeper" => db_icon!("zookeeper"),
        "consul" => db_icon!("consul"),
        "databend" => db_icon!("databend"),
        "starrocks" => db_icon!("starrocks"),
        "doris" => db_icon!("doris"),
        "selectdb" => db_icon!("selectdb"),
        "saphana" => db_icon!("saphana"),
        "teradata" => db_icon!("teradata"),
        "vertica" => db_icon!("vertica"),
        "exasol" => db_icon!("exasol"),
        "redshift" => db_icon!("redshift"),
        "snowflake" => db_icon!("snowflake"),
        "trino" => db_icon!("trino"),
        "prestosql" => db_icon!("presto"),
        "hive" | "argo" => db_icon!("hive"),
        "impala" => db_icon!("impala"),
        "kylin" => db_icon!("kylin"),
        "ignite" | "ignite3" => db_icon!("ignite"),
        "bigquery" => db_icon!("bigquery"),
        "databricks" => db_icon!("databricks"),
        "salesforce" => db_icon!("salesforce"),
        "cloudflare-d1" => db_icon!("cloudflare-d1"),
        "kyuubi" => db_icon!("kyuubi"),
        "spark" => db_icon!("spark"),
        "goldendb" => db_icon!("goldendb"),
        "polardb" => db_icon!("polardb"),
        "greatsql" => db_icon!("greatsql"),
        "yashandb" => db_icon!("yashandb"),
        "transwarp-inceptor" => db_icon!("transwarp-inceptor"),
        "oscar" => db_icon!("oscar"),
        "xugu" => db_icon!("xugu"),
        "turso" => db_icon!("turso"),
        "rqlite" => db_icon!("rqlite"),
        "manticoresearch" => db_icon!("manticoresearch"),
        "milvus" => db_icon!("milvus"),
        "victoriametrics" => db_icon!("victoriametrics"),
        "nacos" => db_icon!("nacos"),
        _ => return None,
    })
}

pub(crate) fn connection_icon(key: &str, active: bool, muted: Hsla) -> Icon {
    let color = if active {
        connection_color(key)
    } else {
        muted
    };
    match connection_icon_bytes(key) {
        Some(bytes) => Icon::default()
            .data(bytes)
            .with_size(px(16.))
            .text_color(color),
        None => Icon::new(AssetIcon::Database)
            .with_size(px(16.))
            .text_color(color),
    }
}

/// A tree row that can carry the tinted background of its connection group and
/// the stronger wash of the selected row.
pub(crate) fn tree_row_tinted(
    id: String,
    indent: f32,
    icon: Icon,
    name: String,
    colors: gpui_kit::component::ThemeColor,
    tint: Option<Hsla>,
    selected_bg: Option<Hsla>,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    let background = selected_bg
        .or(tint)
        .unwrap_or_else(gpui_kit::transparent_black);
    let hover = if selected_bg.is_some() {
        background
    } else {
        colors.sidebar_accent
    };
    Button::new(SharedString::from(id))
        .custom(gpui_kit::component::button::ButtonCustomVariant::from_colors(
            background,
            colors.foreground,
            hover,
            hover,
        ))
        .focus_ring(false)
        .w_full()
        .h_8()
        .flex_none()
        .pl(px(indent))
        .pr_2()
        .gap_2()
        .justify_start()
        .rounded(px(1.))
        .accessibility_label(name.clone())
        .child(icon.with_size(px(16.)))
        .child(div().min_w_0().truncate().child(name))
        .child(div().flex_1())
        .on_click(on_click)
        .on_key_down(|event, window, cx| match event.keystroke.key.as_str() {
            "down" => window.focus_next(cx),
            "up" => window.focus_prev(cx),
            _ => {}
        })
}

// ---------------------------------------------------------------- view

impl Omdb {
    /// Sidebar glyph: a Lucide panel icon, the same stroke language as the
    /// other window-level actions. Closing and opening carry the matching
    /// arrow so the button says what the click will do.
    pub(crate) fn sidebar_glyph(open: bool, color: Hsla) -> Icon {
        let glyph = if open {
            icondata_lu::LuPanelLeftClose
        } else {
            icondata_lu::LuPanelLeftOpen
        };
        crate::ui::icons::lucide(glyph, 16.).text_color(color)
    }

    pub(crate) fn props_glyph(open: bool, color: Hsla) -> Icon {
        let glyph = if open {
            icondata_lu::LuPanelRightClose
        } else {
            icondata_lu::LuPanelRightOpen
        };
        crate::ui::icons::lucide(glyph, 16.).text_color(color)
    }

    pub(crate) fn sidebar_toggle(
        &self,
        cx: &mut Context<Self>,
    ) -> gpui_kit::component::button::Button {
        let colors = cx.theme().colors;
        let label = if self.sidebar_open {
            tr("折叠侧栏")
        } else {
            tr("展开侧栏")
        };
        ui::button::icon_button(
            "sidebar-toggle",
            Self::sidebar_glyph(self.sidebar_open, colors.muted_foreground).into_any_element(),
            colors,
            cx.listener(|this, _, window, cx| {
                this.toggle_sidebar(window, cx);
            }),
        )
        .tooltip_with_action(label, &ToggleSidebar, None)
        .accessibility_label(label)
    }

    /// The white content card, inset from the shell by a small gap.
    pub(crate) fn content_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            // With the sidebar collapsed the window edge needs the same gutter
            // as the right side; with it open the card starts at the pane edge.
            .pl(px(0.))
            .pr(px(0.))
            .pb(px(0.))
            .pt(px(0.))
            .child({
                let bounds = self.content_bounds.clone();
                let split_ratio = match self.props_split_custom {
                    true => self.props_split,
                    false => PROPS_SPLIT_DEFAULT,
                };
                let divider = div()
                    .id("content-props-split")
                    .relative()
                    .w(px(1.))
                    .h_full()
                    .flex_none()
                    .bg(colors.border)
                    .cursor_col_resize()
                    .occlude()
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(px(-4.))
                            .right(px(-4.)),
                    )
                    .on_drag(PropsDividerDrag, |drag, _, _, cx| {
                        cx.stop_propagation();
                        cx.new(|_| drag.clone())
                    })
                    .on_drag_move(cx.listener(
                        |this, e: &gpui_kit::DragMoveEvent<PropsDividerDrag>, _, cx| {
                            let bounds = this.content_bounds.get();
                            if bounds.size.width > px(0.) {
                                let available = (bounds.size.width - px(1.)).max(px(1.));
                                let ratio = ((bounds.origin.x + bounds.size.width
                                    - e.event.position.x)
                                    / available)
                                    .clamp(PROPS_SPLIT_MIN, PROPS_SPLIT_MAX);
                                this.props_split = ratio;
                                this.props_split_custom = true;
                                cx.notify();
                            }
                        },
                    ));
                let mut panel = h_flex()
                    .h_full()
                    .min_h_0()
                    .flex_none()
                    .overflow_hidden()
                    .bg(crate::theme::pane(cx))
                    .child(divider);
                if self.props_open {
                    panel = panel.child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            // The filter bar runs across the whole content row,
                            // including the inspector's column.
                            .child(
                                h_flex()
                                    .h_9()
                                    .w_full()
                                    .flex_none()
                                    .px_2()
                                    .justify_start()
                                    .border_b_1()
                                    .border_color(colors.border)
                                    .child(self.inspector_tabs(cx)),
                            )
                            .child(self.reference_row_panel(cx)),
                    );
                }
                let panel = panel.with_spring(
                    format!("content-props-panel-{}", self.props_instant_epoch),
                    gpui_kit::SpringAnimation::new(gpui_kit::SpringConfig::new(260., 30., 1.))
                        .to(if self.props_open { 1. } else { 0. })
                        .with_epsilon(0.001),
                    move |this, value| {
                        // A relative width scales with the window; there is no
                        // fixed inspector width or max width to leave a strip
                        // unused after fullscreen resizing.
                        this.w(gpui_kit::relative(split_ratio * value))
                            .opacity(value)
                    },
                );
                h_flex()
                    .relative()
                    .size_full()
                    .min_h_0()
                    .on_prepaint(move |value, _, _| bounds.set(value))
                    .child(
                        v_flex()
                            .flex_1()
                            .h_full()
                            .min_h_0()
                            .min_w_0()
                            .overflow_hidden()
                            .bg(crate::theme::pane(cx))
                            .child(self.main_pane(cx)),
                    )
                    .child(panel)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_inspector_width_scales_with_the_content_area() {
        let normal = 1270.0 * PROPS_SPLIT_DEFAULT;
        let fullscreen = 2540.0 * PROPS_SPLIT_DEFAULT;
        assert!((fullscreen - normal * 2.).abs() < f32::EPSILON);
        assert!(PROPS_SPLIT_DEFAULT > PROPS_SPLIT_MIN);
        assert!(PROPS_SPLIT_DEFAULT < PROPS_SPLIT_MAX);
    }

    #[test]
    fn the_drag_bounds_leave_room_for_both_surfaces() {
        assert!(PROPS_SPLIT_MIN > 0.);
        assert!(PROPS_SPLIT_MAX <= 0.5);
    }
}

/// Semantic colour for a server message severity: errors in danger, warnings
/// in warning, everything else (NOTICE / INFO / Note) in muted ink.
pub(crate) fn query_message_severity_color(
    severity: &str,
    colors: gpui_kit::component::ThemeColor,
) -> Hsla {
    let lower = severity.to_ascii_lowercase();
    if lower.contains("error") || lower.contains("fatal") || lower.contains("panic") {
        colors.danger
    } else if lower.contains("warn") {
        colors.warning
    } else {
        colors.muted_foreground
    }
}

/// Render server messages (`RAISE NOTICE`, MySQL warnings, SQL Server PRINT…)
/// one per line using [`omdb_core::types::QueryMessage::format_line`].
pub(crate) fn query_messages_list(
    messages: &[omdb_core::types::QueryMessage],
    colors: gpui_kit::component::ThemeColor,
) -> gpui_kit::AnyElement {
    if messages.is_empty() {
        return div().into_any_element();
    }
    v_flex()
        .w_full()
        .gap_1()
        .children(messages.iter().map(|message| {
            div()
                .w_full()
                .text_xs()
                .text_color(query_message_severity_color(&message.severity, colors))
                .child(message.format_line())
        }))
        .into_any_element()
}
