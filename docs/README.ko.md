<div align="center">

<img src="../assets/logo.png" width="128" alt="Omdb 아이콘" />

# Omdb · Oh My Database

**Rust + GPUI로 구축된 네이티브 데스크톱 데이터베이스 클라이언트**

연결 → 스키마 트리 → 테이블 조회·편집 → SQL 편집기 → Redis 브라우저 → ER 다이어그램 → 구조·데이터 동기화 → 내장 MCP 서버.

[English](../README.md) · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · [Русский](README.ru.md) · [한국어](README.ko.md)

<a href="https://github.com/Cenuon/omdb/releases/latest"><img alt="최신 릴리스" src="https://img.shields.io/github/v/release/Cenuon/omdb?sort=semver&display_name=tag"></a>
<img alt="플랫폼" src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey">
<img alt="Rust" src="https://img.shields.io/badge/Rust-1.100.1-orange">
<a href="../LICENSE"><img alt="라이선스" src="https://img.shields.io/badge/license-Apache--2.0-blue"></a>

[웹사이트](https://cenuon.github.io/omdb) · [다운로드](https://github.com/Cenuon/omdb/releases) · [이슈 제보](https://github.com/Cenuon/omdb/issues) · [아키텍처](../crates/ARCHITECTURE.md)

</div>

---

## 개요

- **순수 Rust + GPUI 네이티브 UI**: Electron, WebView, 브라우저 런타임이나 Node.js 없이 GPU 가속 데스크톱 앱으로 즉시 실행됩니다.
- **자체 포함 인프로세스 데이터베이스 코어**: `crates/omdb-core`가 데스크톱 실행 파일에 직접 링크됩니다(`apps/desktop-gpui/src/backend.rs`). 연결 관리, 메타데이터 조회, 쿼리 실행, 동기화, MCP 도구가 모두 프로세스 내에서 동작하며 별도 데몬이나 수신 포트가 필요하지 않습니다(`crates/omdb-web`은 선택형 웹 서버로 제공).
- **커스텀 Metal 렌더링과 글래스 테마**: 로컬 패치된 `gpui-pre` / `gpui-pre-apple` 스택을 기반으로 블러 글래스(`BackdropBlur`) 테마와 선명한 라이트/다크 테마를 지원합니다.
- **실제 드라이버 기반 데이터**: UI에 표시되는 연결, DB/스키마, 테이블, 컬럼 타입, 제약 조건, Redis 키, 쿼리 결과는 모두 실제 드라이버에서 실시간 반환됩니다.

---

## 스크린샷

동일한 데모 테이블을 6가지 테마로 표시한 화면입니다. 스크린샷은 로컬 샘플 데이터베이스를 사용하며, 모든 데이터는 가상의 데이터입니다.

<p align="center">
  <a href="../assets/screenshots/theme-01.png"><img src="../assets/screenshots/theme-01.png" width="49%" alt="Omdb 데이터 테이블 (라이트 테마)" /></a>
  <a href="../assets/screenshots/theme-02.png"><img src="../assets/screenshots/theme-02.png" width="49%" alt="Omdb 데이터 테이블 (다크 글래스 테마)" /></a>
  <br />
  <a href="../assets/screenshots/theme-03.png"><img src="../assets/screenshots/theme-03.png" width="49%" alt="Omdb 데이터 테이블 (다크 테마)" /></a>
  <a href="../assets/screenshots/theme-04.png"><img src="../assets/screenshots/theme-04.png" width="49%" alt="Omdb 데이터 테이블 (블랙 테마)" /></a>
  <br />
  <a href="../assets/screenshots/theme-05.png"><img src="../assets/screenshots/theme-05.png" width="49%" alt="Omdb 데이터 테이블 (라이트 글래스 테마)" /></a>
  <a href="../assets/screenshots/theme-06.png"><img src="../assets/screenshots/theme-06.png" width="49%" alt="Omdb 데이터 테이블 (쿨 라이트 테마)" /></a>
</p>

---

## 지원 데이터 소스 (104개 프리셋)

| 분류 | 개수 | 지원 엔진 및 플랫폼 |
| --- | :---: | --- |
| **SQL / 관계형** | 16 | MySQL, PostgreSQL, SQL Server, Oracle, MariaDB, Firebird, CockroachDB, DB2, Informix, Cloud Spanner, InterSystems IRIS, InterSystems Caché, Dolt, JDBCX, Custom (MySQL), Custom (PostgreSQL) |
| **분석 및 OLAP** | 25 | ClickHouse, Apache Cloudberry, Databend, Doris, SelectDB, StarRocks, SAP HANA, Teradata, Vertica, Exasol, Amazon Redshift, Snowflake, Trino, PrestoSQL, Hive, Apache Kyuubi, Apache Impala, Apache Spark, Dremio, Kylin, Apache Ignite, Apache Ignite 3, BigQuery, Databricks SQL, Salesforce |
| **분산 및 엔터프라이즈 SQL** | 22 | TiDB, OceanBase, OpenTenBase, GoldenDB, TDSQL, PolarDB (MySQL), GreatSQL, Dameng (DM), KingbaseES, openGauss, GaussDB, GBase, HighGo, KWDB, UXDB, YashanDB, Vastbase, Transwarp Inceptor, ArgoDB, SUNDB, OSCAR, XuguDB |
| **경량 및 임베디드** | 7 | SQLite, DuckDB, Microsoft Access, H2, Turso, RQLite, Cloudflare D1 |
| **문서 / KV / 검색 / 와이드 컬럼** | 12 | MongoDB, Amazon DynamoDB, Redis, Valkey, Elasticsearch, Easysearch, Meilisearch, Apache Solr, Apache CouchDB, Cassandra, Apache HBase, Manticore Search |
| **그래프 및 벡터 / AI** | 6 | Neo4j, NebulaGraph, Qdrant, Milvus, Weaviate, ChromaDB |
| **시계열** | 7 | InfluxDB, InfluxDB 3.x, TDengine, CnosDB, QuestDB, Apache IoTDB, VictoriaMetrics |
| **메시지 큐** | 5 | Apache Pulsar, Apache Kafka, Apache RocketMQ, RabbitMQ, MQTT |
| **레지스트리 및 설정 센터** | 4 | etcd, Apache ZooKeeper, Nacos, Consul |

---

## 주요 기능

### 연결 관리 및 보안
- **4개 탭 연결 마법사**: 엔진별 동적 스키마로 구성된 **기본**, **TLS / SSL**, **전송 / SSH 터널**, **고급** 탭과 원클릭 연결 테스트.
- **사이드바 정리**: 중첩 폴더/그룹, 색상 태그, 별표 즐겨찾기, 연결 프로필 전환, 빈 데이터베이스 숨기기, 빠른 트리 필터링.
- **운영 보호 및 드라이버 스토어**: 운영 DB 보호 검사와 외부 JDBC / sidecar 드라이버 관리를 위한 내장 Driver Store 제공.

### 스키마 및 테이블 데이터 브라우저
- **멀티 탭 작업 공간**: 테이블, SQL 쿼리, DB 개요, ER 다이어그램, Redis 브라우저, 동기화 도구를 동시에 열고 탭을 별도 창으로 분리 가능.
- **구조 검사**: DB/스키마를 펼쳐 테이블, 컬럼, 기본 키, 인덱스, 외래 키, 트리거 및 DDL 확인.
- **대화형 데이터 그리드**: 자동 완성이 지원되는 `WHERE` / `ORDER BY` 필터 바, 컬럼 표시 전환, 정렬, 페이징, 실행 시간/행 수 표시, 인라인 셀 편집 및 행 인스펙터 제공.

### SQL 편집기
- **Tree-sitter SQL 구문 강조**: 키워드, 테이블명, 컬럼명 자동 완성 지원.
- **스마트 실행**: 커서 위치 문장 또는 선택 영역 실행(`Cmd+Enter`), SQL 포맷팅 및 쿼리 기록 지원.

### Redis & Valkey 작업 공간
- **논리 DB 트리 통합**: 사이드바에 `db0..dbN`과 각 DB의 키 개수를 표시하며 더블 클릭으로 해당 키 브라우저 실행.
- **키 스캐너 및 값 편집기**: `SCAN` 점진 스캔, 패턴/타입 필터(`String`, `Hash`, `List`, `Set`, `ZSet`, `Stream`, `JSON`), TTL 편집, 키 생성/이름 변경/삭제, JSON 포맷팅을 포함한 타입별 에디터 제공.
- **명령 콘솔**: 히스토리가 지원되는 Redis 명령 콘솔 및 위험 명령 실행 전 안전 확인 대화상자.

### 대화형 ER 다이어그램
- **시각적 캔버스**: 점 격자 배경의 무한 캔버스에 드래그 가능한 테이블 카드와 물리 외래 키 및 추론 관계의 직교 라우팅 연결선 표시.
- **탐색 및 레이아웃 저장**: `25%–200%` 줌, 팬, 테이블 검색/포커스, 주석 및 추론 선 토글, 실행 취소/다시 실행(Undo/Redo), DB별 레이아웃 저장.
- **내보내기**: **SVG** 및 **Mermaid** ER 다이어그램 내보내기 지원.

### 스키마 동기화 및 데이터 동기화
- **스키마 동기화(Schema Sync)**: 연결/DB 간 테이블, 함수, 시퀀스, 규칙, 소유자 차이를 비교하고 추가·수정·삭제 필터링, 정방향 동기화 SQL 및 롤백 SQL 미리보기, 실시간 실행 로그 제공.
- **데이터 동기화(Data Sync)**: **행 단위 차이 비교 동기화**와 **대량 테이블 전송**(`Append`, `Upsert`, `Overwrite`, 배치 크기 `500 / 1000 / 2000 / 5000`, 실시간 진행률) 모두 지원.

### 데이터 가져오기 및 내보내기
- **내보내기**: CSV, JSON, Markdown, HTML, SQL `INSERT`, TXT, Excel(`XLSX`).
- **가져오기 마법사**: CSV, TSV(`tab`), JSON, Excel(`.xlsx`, `.xls`, `.xlsm`, `.xlsb`, `.ods`), SQL 파일을 테이블로 가져오기.

### 내장 MCP(Model Context Protocol) 서버
- **전송 방식**: 로컬 `stdio`(권장) 및 Bearer 토큰 생성/회전이 가능한 로컬 `HTTP` 리스너.
- **계층형 정책**: `데이터베이스 > 연결 > 그룹 > 전역` 상속 규칙으로 읽기 전용, 쓰기, 위험 SQL 제어.
- **승인 및 감사 기록**: 고위험 SQL/도구 호출 시 앱 내 승인 창이 표시되며 전용 **MCP 호출 기록** 탭에서 검색, 보관 개수 설정, 정리가 가능.

### 사용자 관리 및 맞춤 설정
- **사용자 및 권한**: DB 사용자 조회, 생성, 편집, 복제 및 권한 관리.
- **테마 및 타이포그래피**: 라이트, 다크, 글래스 라이트, 글래스 다크 모드 및 15개 프리셋(`Omdb Black/Dark/Light`, `Gruvbox`, `Catppuccin`, `GitHub`, `Tokyo Night`, `Dracula`, `One`), **VS Code** / **Zed** 테마 가져오기, UI/데이터/쿼리 글꼴 및 `75%–175%` UI 배율 지원.
- **키맵 편집기 및 다국어**: `keymap.json`에 저장되는 실시간 단축키 편집기, 5개 언어 UI(한국어 / English / 简体中文 / 日本語 / Русский + 시스템 따르기), 시작 시 GitHub Releases 업데이트 확인.

---

## 기본 단축키

| 동작 | 기본 단축키 | 컨텍스트 |
| --- | --- | --- |
| 현재 보기 및 트리 새로 고침 | `Cmd+R` | 전역 |
| 새 SQL 쿼리 탭 | `Cmd+Y` | 전역 |
| 쿼리 실행 | `Cmd+Enter` | 편집기 (`Input`) |
| 현재 탭 닫기 | `Cmd+W` | 작업 공간 (`Workspace`) |
| 설정 열기 | `Cmd+,` | 전역 |
| 키맵 편집기 열기 | `Cmd+K Cmd+S` | 전역 |
| 테마 선택기 열기 | `Cmd+K Cmd+T` | 전역 |
| Omdb 종료 | `Cmd+Q` | 전역 |

---

## 다운로드 및 설치

설치 패키지는 자체 포함형으로, 데이터베이스 코어가 앱 바이너리에 내장되어 있어 별도 서비스나 대기 포트가 필요 없습니다.

- **macOS Apple Silicon**: `Omdb-<version>-arm64.dmg`(권장) 또는 `Omdb-<version>-arm64-mac.zip`.
- **macOS Intel**: `Omdb-<version>.dmg` 또는 `Omdb-<version>-mac.zip`.
- **Windows x64**: `Omdb-<version>-windows-x64.zip`을 압축 해제하고 `Omdb.exe`를 실행하세요.
- **Linux x64**: Debian/Ubuntu는 `Omdb-<version>-linux-x64.deb`, 포터블 버전은 `Omdb-<version>-linux-x64.tar.gz`입니다.
- 모든 패키지는 [GitHub Releases](https://github.com/Cenuon/omdb/releases)에서 제공되며, 버전별 변경 사항은 [변경 로그](../CHANGELOG.md)에 정리되어 있습니다.

**첫 실행 안내**

- macOS는 Apple Developer ID 공증이 아닌 로컬 서명이므로 처음 실행할 때 `Omdb.app`을 우클릭 → **열기**를 선택하세요.
- Windows 패키지는 서명되지 않아 SmartScreen 확인이 나타날 수 있습니다: **추가 정보** → **실행**.
- Linux tar.gz는 압축을 풀고 폴더에서 `./Omdb`를 실행하세요.

**로컬 데이터 경로**

- macOS: `~/Library/Application Support/Omdb/omdb-web/`
- Windows: `%APPDATA%\Omdb\omdb-web\`
- Linux: `${XDG_DATA_HOME:-~/.local/share}/Omdb/omdb-web/`
- 연결, 쿼리 기록, 앱 상태가 이 디렉터리에 저장됩니다. 키맵은 옆의 `Omdb/keymap.json`에 있고, 내보내기는 기본적으로 시스템 다운로드 폴더를 사용합니다. `OMDB_DATA_DIR`로 데이터 디렉터리를 재정의할 수 있습니다.

---

## 소스에서 빌드 및 테스트

**Rust 1.100+** 가 필요합니다(CI 릴리스 빌드는 **Rust 1.100.1** 고정). 전체 데스크톱 앱이 순수 Rust로 작성되어 Node.js가 필요 없습니다.

```bash
# 데스크톱 앱 빌드 및 실행 (release)
make dev

# 데스크톱 앱만 빌드 (release)
make build

# dist/desktop-gpui/에 .app / .dmg / .zip 생성
make package-macos

# 빠른 워크스페이스 체크 및 테스트
make cargo-check-fast
make cargo-test-fast
```

`cargo`를 직접 실행하는 경우:

```bash
cd apps/desktop-gpui
cargo run --release

# 데스크톱 단위 테스트
cargo test --manifest-path apps/desktop-gpui/Cargo.toml --bin omdb -- --skip http_service_requires_token_and_serves_safe_tools

# 헤드리스 Metal 배경 블러/오버레이 픽셀 테스트 (macOS)
cargo test --manifest-path apps/desktop-gpui/Cargo.toml --test backdrop_blur
```

개발 데이터를 격리하려면 `OMDB_DATA_DIR`을 지정하세요. `make dev-backend`는 선택형 `omdb-web` 서버(`127.0.0.1:4225`)를 단독 실행하며 데스크톱 앱은 이를 사용하지 않습니다.

### 패키징 및 릴리스

```bash
sh apps/desktop-gpui/scripts/package-macos.sh arm64

# Windows: 포터블 zip 생성(Windows에서 실행)
pwsh -File apps/desktop-gpui/scripts/package-windows.ps1

# Linux: tar.gz 및 .deb 생성(Linux에서 실행)
sh apps/desktop-gpui/scripts/package-linux.sh
```

릴리스 게시 절차:

1. [CHANGELOG.md](../CHANGELOG.md)에 `## [<version>]` 섹션을 추가합니다. 워크플로가 이를 릴리스 노트로 사용합니다.
2. `apps/desktop-gpui/Cargo.toml`의 `version`을 올리고 `apps/desktop-gpui/Cargo.lock`을 동기화합니다.
3. 커밋 및 태그 푸시: `git tag -a desktop-v<version> -m "Omdb <version>" && git push origin main desktop-v<version>`.
4. GitHub Actions [desktop-gpui-release](../.github/workflows/desktop-gpui-release.yml) 워크플로가 macOS arm64/Intel `.dmg`/`.zip`, Windows x64 zip, Linux x64 `.tar.gz`/`.deb`를 빌드하고 변경 로그를 릴리스 노트로 게시합니다. 수동 `workflow_dispatch`는 빌드만 수행하고 게시하지 않습니다.

---

## 아키텍처 및 저장소 구조

```text
desktop / web / cli / mcp
            │
         omdb-core
            ├── omdb-drivers ── omdb-sql ── omdb-types
            │       ├── omdb-types
            │       ├── omdb-platform
            │       └── omdb-sqlite-worker
            ├── omdb-plugin-runtime ── omdb-types + omdb-platform
            ├── omdb-ai-provider ── omdb-platform
            ├── omdb-formats
            ├── omdb-sql / omdb-types
            └── omdb-platform
```

크레이트 경계 및 검증 규칙은 [crates/ARCHITECTURE.md](../crates/ARCHITECTURE.md)를 참고하세요.

```text
apps/desktop-gpui/        Rust + GPUI 네이티브 데스크톱 클라이언트 (Metal 렌더러, 화면 뷰, 동기화, ER, Redis, MCP UI)
crates/omdb-core/         데스크톱 바이너리에 직접 링크되는 인프로세스 데이터베이스 코어
crates/omdb-drivers/      네이티브 드라이버, SSH/TLS 터널, JDBC / sidecar 런타임
crates/omdb-sql/          SQL 렉서/파서, 방언 레지스트리, 위험 분석, DDL/DML 및 스키마 비교 플래너
crates/omdb-formats/      CSV / XLSX / 텍스트 / 날짜 포맷터 및 ZIP 인코더
crates/omdb-plugin-runtime/ 플러그인 매니페스트, 서명, Marketplace, 서브프로세스 호스트 브리지
crates/omdb-ai-provider/  AI 프로바이더 및 CLI 어댑터
crates/omdb-platform/     프로세스, 경로, 프록시, 다운로드, 버전 비교 및 프롬프트 게이트웨이
crates/omdb-types/        연결 설정, DB 식별자, 쿼리/메타데이터 DTO
crates/omdb-mcp/          Model Context Protocol 서버 크레이트
crates/omdb-cli/          CLI 클라이언트
crates/omdb-web/          선택형 독립 웹 백엔드
docs/                     다국어 README 문서
plugins/                  연결 타입 YAML, 방언 YAML, 런타임 DML 매핑 규칙
skills/omdb/              CLI 내장 agent skill
vendor/                   로컬 호환성 패치 (GPUI Metal 스택 및 레거시 드라이버 수정)
assets/                   앱 아이콘 및 아트워크
tests/fixtures/           Rust 테스트 픽스처
```

---

## 라이선스 및 감사의 말

본 프로젝트는 [Apache-2.0](../LICENSE) 라이선스를 따릅니다.

초기 구현은 [t8y2/dbx](https://github.com/t8y2/dbx)에서 시작되었습니다. 기반을 마련해 준 원작자와 기여자분들께 감사드리며, 업스트림 `NOTICE` 파일이 저장소에 그대로 보존되어 있습니다.
