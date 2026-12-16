export type CategoryId =
  | "all"
  | "sql"
  | "olap"
  | "dist"
  | "embedded"
  | "nosql"
  | "graph_ai"
  | "timeseries"
  | "mq"
  | "registry";

export interface CategoryMeta {
  id: CategoryId;
  zh: string;
  en: string;
}

export interface DataSourceItem {
  name: string;
  zhAlias: string;
  cat: Exclude<CategoryId, "all">;
  icon: string;
  darkTile?: boolean;
}

export const CATEGORIES: CategoryMeta[] = [
  { id: "all", zh: "全部", en: "All" },
  { id: "sql", zh: "SQL / 关系型", en: "SQL / Relational" },
  { id: "olap", zh: "分析型与 OLAP", en: "Analytics & OLAP" },
  { id: "dist", zh: "分布式与国产企业级", en: "Distributed & Enterprise" },
  { id: "embedded", zh: "轻量与嵌入式", en: "Lightweight & Embedded" },
  { id: "nosql", zh: "文档 / KV / 搜索 / 宽列", en: "Document / KV / Search" },
  { id: "graph_ai", zh: "图数据库与向量 / AI", en: "Graph & Vector / AI" },
  { id: "timeseries", zh: "时序数据库", en: "Time-Series" },
  { id: "mq", zh: "消息队列", en: "Message Queues" },
  { id: "registry", zh: "注册与配置中心", en: "Registry & Config" },
];

// Exact 104 Data Sources matching README.md (16+25+22+7+12+6+7+5+4 = 104)
export const DATA_SOURCES: DataSourceItem[] = [
  // SQL / Relational (16)
  { name: "MySQL", zhAlias: "mysql 关系型", cat: "sql", icon: "mysql" },
  { name: "PostgreSQL", zhAlias: "pg postgres", cat: "sql", icon: "postgres" },
  { name: "SQL Server", zhAlias: "mssql sqlserver", cat: "sql", icon: "sqlserver" },
  { name: "Oracle", zhAlias: "oracle", cat: "sql", icon: "oracle" },
  { name: "MariaDB", zhAlias: "mariadb", cat: "sql", icon: "mariadb" },
  { name: "Firebird", zhAlias: "firebird", cat: "sql", icon: "firebird" },
  { name: "CockroachDB", zhAlias: "cockroachdb", cat: "sql", icon: "cockroachdb" },
  { name: "DB2", zhAlias: "ibm db2", cat: "sql", icon: "db2" },
  { name: "Informix", zhAlias: "informix", cat: "sql", icon: "informix", darkTile: true },
  { name: "Cloud Spanner", zhAlias: "google spanner", cat: "sql", icon: "spanner" },
  { name: "InterSystems IRIS", zhAlias: "iris", cat: "sql", icon: "iris" },
  { name: "InterSystems Caché", zhAlias: "cache", cat: "sql", icon: "iris" },
  { name: "Dolt", zhAlias: "dolt git sql", cat: "sql", icon: "dolt" },
  { name: "JDBCX", zhAlias: "jdbcx jdbc", cat: "sql", icon: "jdbcx" },
  { name: "Custom (MySQL)", zhAlias: "自定义 mysql", cat: "sql", icon: "mysql" },
  { name: "Custom (PostgreSQL)", zhAlias: "自定义 postgresql", cat: "sql", icon: "postgres" },

  // Analytics & OLAP (25)
  { name: "ClickHouse", zhAlias: "clickhouse ch", cat: "olap", icon: "clickhouse" },
  { name: "Apache Cloudberry", zhAlias: "cloudberry", cat: "olap", icon: "cloudberry" },
  { name: "Databend", zhAlias: "databend", cat: "olap", icon: "databend" },
  { name: "Doris", zhAlias: "apache doris", cat: "olap", icon: "doris" },
  { name: "SelectDB", zhAlias: "selectdb", cat: "olap", icon: "selectdb" },
  { name: "StarRocks", zhAlias: "starrocks", cat: "olap", icon: "starrocks" },
  { name: "SAP HANA", zhAlias: "saphana", cat: "olap", icon: "saphana" },
  { name: "Teradata", zhAlias: "teradata", cat: "olap", icon: "teradata" },
  { name: "Vertica", zhAlias: "vertica", cat: "olap", icon: "vertica", darkTile: true },
  { name: "Exasol", zhAlias: "exasol", cat: "olap", icon: "exasol" },
  { name: "Amazon Redshift", zhAlias: "aws redshift", cat: "olap", icon: "redshift" },
  { name: "Snowflake", zhAlias: "snowflake", cat: "olap", icon: "snowflake" },
  { name: "Trino", zhAlias: "trino", cat: "olap", icon: "trino" },
  { name: "PrestoSQL", zhAlias: "presto", cat: "olap", icon: "presto" },
  { name: "Hive", zhAlias: "apache hive", cat: "olap", icon: "hive" },
  { name: "Apache Kyuubi", zhAlias: "kyuubi", cat: "olap", icon: "kyuubi" },
  { name: "Apache Impala", zhAlias: "impala", cat: "olap", icon: "impala" },
  { name: "Apache Spark", zhAlias: "spark sql", cat: "olap", icon: "spark" },
  { name: "Dremio", zhAlias: "dremio", cat: "olap", icon: "dremio" },
  { name: "Kylin", zhAlias: "apache kylin", cat: "olap", icon: "kylin" },
  { name: "Apache Ignite", zhAlias: "ignite", cat: "olap", icon: "ignite" },
  { name: "Apache Ignite 3", zhAlias: "ignite 3", cat: "olap", icon: "ignite" },
  { name: "BigQuery", zhAlias: "google bigquery", cat: "olap", icon: "bigquery" },
  { name: "Databricks SQL", zhAlias: "databricks", cat: "olap", icon: "databricks" },
  { name: "Salesforce", zhAlias: "salesforce", cat: "olap", icon: "salesforce" },

  // Distributed & Enterprise SQL (22)
  { name: "TiDB", zhAlias: "pingcap tidb", cat: "dist", icon: "tidb" },
  { name: "OceanBase", zhAlias: "oceanbase ob", cat: "dist", icon: "oceanbase" },
  { name: "OpenTenBase", zhAlias: "opentenbase", cat: "dist", icon: "opentenbase" },
  { name: "GoldenDB", zhAlias: "金篆 goldendb", cat: "dist", icon: "goldendb" },
  { name: "TDSQL", zhAlias: "腾讯 tdsql", cat: "dist", icon: "tdsql" },
  { name: "PolarDB (MySQL)", zhAlias: "阿里 polardb", cat: "dist", icon: "polardb" },
  { name: "GreatSQL", zhAlias: "万里开源 greatsql", cat: "dist", icon: "greatsql" },
  { name: "Dameng (DM)", zhAlias: "达梦 dm8", cat: "dist", icon: "dm" },
  { name: "KingbaseES", zhAlias: "人大金仓 kingbase", cat: "dist", icon: "kingbase" },
  { name: "openGauss", zhAlias: "opengauss", cat: "dist", icon: "opengauss" },
  { name: "GaussDB", zhAlias: "华为 gaussdb", cat: "dist", icon: "gaussdb" },
  { name: "GBase", zhAlias: "南大通用 gbase", cat: "dist", icon: "gbase" },
  { name: "HighGo", zhAlias: "瀚高 highgo", cat: "dist", icon: "highgo" },
  { name: "KWDB", zhAlias: "浪潮 kwdb", cat: "dist", icon: "kwdb" },
  { name: "UXDB", zhAlias: "优炫 uxdb", cat: "dist", icon: "uxdb" },
  { name: "YashanDB", zhAlias: "崖山 yashandb", cat: "dist", icon: "yashandb" },
  { name: "Vastbase", zhAlias: "海量 vastbase", cat: "dist", icon: "vastbase" },
  { name: "Transwarp Inceptor", zhAlias: "星环 inceptor", cat: "dist", icon: "transwarp-inceptor" },
  { name: "ArgoDB", zhAlias: "星环 argodb", cat: "dist", icon: "database" },
  { name: "SUNDB", zhAlias: "科蓝 sundb", cat: "dist", icon: "sundb" },
  { name: "OSCAR", zhAlias: "神通 oscar", cat: "dist", icon: "oscar" },
  { name: "XuguDB", zhAlias: "虚谷 xugu", cat: "dist", icon: "xugu" },

  // Lightweight & Embedded (7)
  { name: "SQLite", zhAlias: "sqlite 嵌入式", cat: "embedded", icon: "sqlite" },
  { name: "DuckDB", zhAlias: "duckdb", cat: "embedded", icon: "duckdb" },
  { name: "Microsoft Access", zhAlias: "access mdb accdb", cat: "embedded", icon: "access" },
  { name: "H2", zhAlias: "h2 database", cat: "embedded", icon: "h2" },
  { name: "Turso", zhAlias: "libsql turso", cat: "embedded", icon: "turso" },
  { name: "RQLite", zhAlias: "rqlite", cat: "embedded", icon: "rqlite" },
  { name: "Cloudflare D1", zhAlias: "d1 cloudflare", cat: "embedded", icon: "cloudflare-d1" },

  // Document, KV, Search & Wide-Column (12)
  { name: "MongoDB", zhAlias: "mongo mongodb", cat: "nosql", icon: "mongodb" },
  { name: "Amazon DynamoDB", zhAlias: "dynamodb", cat: "nosql", icon: "dynamodb" },
  { name: "Redis", zhAlias: "redis", cat: "nosql", icon: "redis" },
  { name: "Valkey", zhAlias: "valkey", cat: "nosql", icon: "valkey" },
  { name: "Elasticsearch", zhAlias: "es elasticsearch", cat: "nosql", icon: "elasticsearch" },
  { name: "Easysearch", zhAlias: "easysearch", cat: "nosql", icon: "easysearch" },
  { name: "Meilisearch", zhAlias: "meilisearch", cat: "nosql", icon: "meilisearch" },
  { name: "Apache Solr", zhAlias: "solr", cat: "nosql", icon: "solr" },
  { name: "Apache CouchDB", zhAlias: "couchdb", cat: "nosql", icon: "couchdb" },
  { name: "Cassandra", zhAlias: "cassandra", cat: "nosql", icon: "cassandra" },
  { name: "Apache HBase", zhAlias: "hbase", cat: "nosql", icon: "hbase" },
  { name: "Manticore Search", zhAlias: "manticore", cat: "nosql", icon: "manticoresearch" },

  // Graph & Vector / AI (6)
  { name: "Neo4j", zhAlias: "neo4j cypher 图", cat: "graph_ai", icon: "neo4j" },
  { name: "NebulaGraph", zhAlias: "nebula 图数据库", cat: "graph_ai", icon: "nebula" },
  { name: "Qdrant", zhAlias: "qdrant vector 向量", cat: "graph_ai", icon: "qdrant" },
  { name: "Milvus", zhAlias: "milvus vector 向量", cat: "graph_ai", icon: "milvus" },
  { name: "Weaviate", zhAlias: "weaviate vector", cat: "graph_ai", icon: "weaviate" },
  { name: "ChromaDB", zhAlias: "chroma chromadb", cat: "graph_ai", icon: "chromadb" },

  // Time-Series (7)
  { name: "InfluxDB", zhAlias: "influxdb 时序", cat: "timeseries", icon: "influxdb" },
  { name: "InfluxDB 3.x", zhAlias: "influxdb3", cat: "timeseries", icon: "influxdb" },
  { name: "TDengine", zhAlias: "涛思 tdengine", cat: "timeseries", icon: "tdengine" },
  { name: "CnosDB", zhAlias: "cnosdb", cat: "timeseries", icon: "cnosdb" },
  { name: "QuestDB", zhAlias: "questdb", cat: "timeseries", icon: "questdb" },
  { name: "Apache IoTDB", zhAlias: "iotdb", cat: "timeseries", icon: "iotdb" },
  { name: "VictoriaMetrics", zhAlias: "victoriametrics", cat: "timeseries", icon: "victoriametrics" },

  // Message Queues (5)
  { name: "Apache Pulsar", zhAlias: "pulsar mq", cat: "mq", icon: "pulsar" },
  { name: "Apache Kafka", zhAlias: "kafka mq", cat: "mq", icon: "kafka" },
  { name: "Apache RocketMQ", zhAlias: "rocketmq", cat: "mq", icon: "rocketmq" },
  { name: "RabbitMQ", zhAlias: "rabbitmq amqp", cat: "mq", icon: "rabbitmq" },
  { name: "MQTT", zhAlias: "mqtt broker", cat: "mq", icon: "mqtt" },

  // Registry & Config Centers (4)
  { name: "etcd", zhAlias: "etcd k8s", cat: "registry", icon: "etcd" },
  { name: "Apache ZooKeeper", zhAlias: "zookeeper zk", cat: "registry", icon: "zookeeper" },
  { name: "Nacos", zhAlias: "nacos 配置中心", cat: "registry", icon: "nacos" },
  { name: "Consul", zhAlias: "consul", cat: "registry", icon: "consul" },
];
