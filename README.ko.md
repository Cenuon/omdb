<div align="center">

<img src="assets/logo.png" width="128" alt="Omdb 아이콘" />

# Omdb · Oh My Database

**Rust + GPUI로 만든 네이티브 데스크톱 데이터베이스 클라이언트**

연결 → 스키마 트리 → 테이블 데이터 보기 → SQL 쿼리, 모두 실제 백엔드로 동작합니다.

[简体中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [Русский](README.ru.md) · [한국어](README.ko.md)

<a href="https://github.com/Cenuon/omdb/releases/latest"><img alt="최신 릴리스" src="https://img.shields.io/github/v/release/Cenuon/omdb?sort=semver&display_name=tag"></a>
<img alt="플랫폼" src="https://img.shields.io/badge/platform-macOS%20Apple%20Silicon-lightgrey">
<img alt="Rust" src="https://img.shields.io/badge/Rust-1.100.1-orange">
<a href="LICENSE"><img alt="라이선스" src="https://img.shields.io/badge/license-Apache--2.0-blue"></a>

[다운로드](https://github.com/Cenuon/omdb/releases) · [문제 보고](https://github.com/Cenuon/omdb/issues)

</div>

---

## 무엇인가

- **데스크톱 앱**: Rust + GPUI 네이티브 UI. 브라우저 런타임 없이 바로 실행됩니다.
- **데이터베이스 계층**: `crates/omdb-core`가 앱 프로세스에 직접 링크됩니다(`apps/desktop-gpui/src/backend.rs`). 연결, 스키마, 쿼리가 모두 프로세스 안에서 실행되며 로컬 포트도 하위 프로세스도 없습니다. `crates/omdb-web`은 선택적인 Rust 웹 서비스이며 데스크톱 앱은 이에 의존하지 않습니다.
- **데이터 출처**: UI에 표시되는 연결, 데이터베이스/스키마, 테이블, 컬럼, 행은 모두 실제 데이터베이스 계층이 반환한 값입니다.

지원 데이터베이스: MySQL / PostgreSQL / SQLite / Redis / MongoDB / DuckDB / SQL Server / Dameng 등.

## 기능

- **연결 관리**: 연결 생성·편집·복제·삭제, 연결 프로필 전환, 그룹, 색상 태그, 별표, 빈 데이터베이스 숨기기.
- **구조 탐색**: 데이터베이스/스키마에서 테이블 목록을 펼치고 테이블 구조, 컬럼, 인덱스, 외래 키, 트리거를 확인.
- **데이터 보기**: 실제 컬럼 타입과 기본 키, 컬럼 표시/숨기기, 정렬과 페이징, 행 수와 쿼리 시간.
- **SQL 편집기**: 구문 강조, 키워드와 테이블 이름 자동 완성, 선택 문장 실행.
- **결과 내보내기**: CSV / JSON / Markdown / HTML / SQL INSERT / TXT / XLSX.
- **가져오기 마법사**: 로컬 파일 데이터를 테이블로 가져오기.
- **키맵 편집기**: 메인 창 탭에서 액션 검색, 새 단축키 기록, 키 충돌 감지, 컨텍스트별 필터. 변경은 즉시 적용되고 `keymap.json`에 저장됩니다.
- **설정**: 연결, 일반, 모양, MCP, 드라이버, 정보 페이지.
- **MCP 서비스**: 로컬 stdio와 HTTP 두 방식, 기능과 권한은 앱 안에서 관리합니다.
- **사용자 관리**: 사용자와 권한 보기·편집.
- **테마와 언어**: 여러 라이트/다크/글래스 테마. 시스템 따르기 / 중국어 간체 / English / 日本語 / Русский / 한국어.
- **업데이트 확인**: 시작 시 GitHub Releases를 확인합니다.

## 다운로드와 설치

설치 패키지는 자체 포함형입니다. 데이터베이스 계층이 앱 프로세스에 들어 있어 별도 서비스를 설치·실행할 필요가 없고 대기 포트도 없습니다.

- macOS Apple Silicon: `Omdb-<버전>-arm64.dmg`(권장) 또는 `Omdb-<버전>-arm64-mac.zip`
- Apple Developer ID 서명이 없습니다. 처음 실행할 때 앱 아이콘을 우클릭 → 열기를 선택하세요.
- 연결과 쿼리 기록 등 데이터는 `~/Library/Application Support/Omdb/omdb-web/`에 저장되며 기존 디렉터리에서 이전되었습니다.
- 키맵 재정의는 `~/Library/Application Support/Omdb/keymap.json`에 저장됩니다.

## 소스에서 실행

Rust 1.100+가 필요합니다(릴리스 빌드는 1.100.1). 앱은 전부 Rust로 구현되어 Node가 필요 없습니다.

```bash
# 데스크톱 앱 빌드 및 실행(release)
make dev

# 데스크톱 앱만 빌드
make build

# 현재 Mac 아키텍처용 .app / .dmg / zip 생성(출력: dist/desktop-gpui/)
make package-macos
```

cargo를 직접 사용할 수도 있습니다.

```bash
cd apps/desktop-gpui
cargo run --release
```

개발 실행과 패키지 버전 모두 `~/Library/Application Support/Omdb/omdb-web/`에 연결과 기록을 저장합니다. 개발 데이터를 분리하려면 `OMDB_DATA_DIR`를 다른 디렉터리로 지정하세요.

`make dev-backend`는 선택적인 `omdb-web` 웹 서비스를 따로 실행합니다(`127.0.0.1:4225`). 데스크톱 앱은 이를 사용하지 않습니다.

## 패키징과 릴리스

```bash
sh apps/desktop-gpui/scripts/package-macos.sh arm64
# 출력:
#   dist/desktop-gpui/Omdb.app
#   dist/desktop-gpui/Omdb-<버전>-arm64.dmg
#   dist/desktop-gpui/Omdb-<버전>-arm64-mac.zip
```

새 버전 배포:

1. `apps/desktop-gpui/Cargo.toml`의 `version` 수정;
2. 커밋·푸시 후 태그: `git tag desktop-v<버전> && git push origin main desktop-v<버전>`;
3. GitHub Actions의 `desktop-gpui-release` 워크플로가 arm64 `.dmg` / `.zip`을 빌드해 Release를 게시합니다.

## 디렉터리 구조

```
apps/desktop-gpui/        Rust + GPUI 데스크톱 앱
crates/omdb-core/         데이터베이스 코어(데스크톱 프로세스에 링크)
crates/omdb-*             드라이버, SQL 방언, 선택적 웹 서비스 등 Rust crate
plugins/connection-types/ 연결 타입 YAML(빌드 시 입력)
plugins/dialects/         방언 YAML(빌드 시 입력)
plugins/mappings/         DML 매핑 규칙(실행 시 입력)
skills/omdb/              CLI에 내장된 agent skill
vendor/                   의존성 로컬 패치
assets/                   README 이미지
tests/fixtures/           Rust 테스트 픽스처
```

## 라이선스 및 감사의 말

이 프로젝트는 [Apache-2.0](LICENSE)을 따릅니다.

이 프로젝트는 [t8y2/dbx](https://github.com/t8y2/dbx)에서 시작되었습니다. 기반을 마련한 작성자와 기여자들에게 감사드립니다. 업스트림 `NOTICE`도 함께 유지합니다.