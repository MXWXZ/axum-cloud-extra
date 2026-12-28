# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Overview

Rust workspace providing extra tools (helpers, proc macros) for [Axum Cloud](https://github.com/MXWXZ/axum-cloud). Edition 2024. Two crates:

- `axum-cloud-extra/` — the library. Every module is behind a cargo feature: `hyuuid`, `axum`, `api`, `entity`, `utils`, `seaorm`, `macros`. Default = `axum`, `api`, `entity`, `seaorm`, `macros` (`utils` is pulled in via `api`, `hyuuid` via `axum`/`api`). This is a port of `actix-cloud-extra`; the `logger` feature was intentionally not migrated because axum-cloud ships its own logger.
- `axum-cloud-extra-macros/` — proc macros (`default_repo`, `entity_id`, `entity_timestamp`, `entity_behavior`, `partial_entity`). Has a `seaorm` feature toggled by the main crate's `seaorm` feature (`axum-cloud-extra-macros?/seaorm`, so enabling `seaorm` alone does not pull the proc-macro crate).

## Commands

- `make check` — clippy (`--all-features --all-targets -D clippy::all`) + `cargo fmt --check`. CI gate.
- `make test` — `cargo test --all-features`
- `make test-features` — run tests with no features and each feature individually
- `cargo hack check -p axum-cloud-extra -p axum-cloud-extra-macros --each-feature --no-dev-deps` — per-feature build check (CI)
- Single test: `cargo test --all-features hyuuid::tests::parse_ok` (unit tests are inline `#[cfg(test)]` modules in the feature modules; macro tests live in `axum-cloud-extra/tests/macros_repo.rs` and `macros_entity.rs`; axum integration tests live in `tests/axum.rs`)
- `make doc` — build docs on **nightly** with `--cfg docsrs` (matches docs.rs config)

Because everything is feature-gated, `--all-features` builds can pass while a single feature fails to build alone. When changing feature wiring or cfg gates, verify with `make test-features` (or `cargo check --no-default-features` and per-feature `cargo check -F <feature>`).

## Architecture

### Macros generate code that references the main crate's paths

`axum-cloud-extra-macros` has no dependency on the main crate, but its expanded code hard-codes paths like `axum_cloud_extra::api::Condition`, `axum_cloud_extra::HyUuid`, `axum_cloud_extra::Result`/`Error`, and `axum_cloud_extra::entity::DefaultColumnTrait` (see `default_repo` and `entity_timestamp` in `axum-cloud-extra-macros/src/lib.rs`). Renaming/moving public items in the main crate silently breaks the macros at downstream expansion time — keep the two crates in sync conceptually.

### Entity macro stacking (seaorm)

`entity_id` and `entity_timestamp` work by appending private helper methods (`entity_id`, `entity_timestamp`) to the same `impl ActiveModel` block. `entity_behavior` then appends `before_save` to that block which calls both helpers — so all three must be applied to the same impl, and `#[entity_behavior]` goes on `impl ActiveModelBehavior`, not `impl ActiveModel`. `entity_timestamp` additionally emits `impl DefaultColumnTrait for Column`, which is what `api::Condition::add_time` consumes.

### `Condition` is the query hub

`api::Condition` wraps a `sea_orm::Condition` + optional `PaginationParam` + sort list. `default_repo`-generated CRUD (`find`, `count`, …) all funnel through `Condition::build`/`select_page`. `PaginationParam` applies `#[validate]` ranges (`page >= 1`, `1 <= size <= 100`) and is used both for SQL pagination (`SelectPage` trait) and in-memory splitting (`split`). The `api` module is split into `api/pagination.rs` (`PageData`, `PaginationParam`, `SelectPage`), `api/condition.rs` (`Condition`, `IntoExpr`), `api/qs.rs` (`QsQuery`) and `api/request.rs` (`IDsReq`, `OptionIDsReq`, `TimeParam`, `unique_validator`); `api/mod.rs` re-exports everything under the original `api::*` paths.

### `HyUuid` is the universal ID type

Wrapped `uuid::Uuid` serialized/deserialized strictly as a 36-char hyphenated string, `DeriveValueType` for SeaORM. `TryFromU64` is deliberately unimplemented — entities using it must have non-auto-increment PKs. `entity_id(HyUuid::new())` is the typical id generator.

### Axum integration (`axum` feature)

- `Error` (defined in `error.rs` under `hyuuid`) implements `axum::response::IntoResponse` under `#[cfg(feature = "axum")]`: UUID and pagination variants → `400 Bad Request` with the plain-text `Display` message; `Error::Db` → opaque `500 Internal Server Error` with an empty body (matches axum-cloud's `ResponseError` policy). The match is exhaustive without a wildcard so new variants force an explicit status decision.
- `lib.rs` re-exports `axum` 0.8 and `axum-valid` 0.25 (`pub use axum; pub use axum_valid;`) under the `axum` feature. `api` enables `axum`, so `Valid<Query<PaginationParam>>` / `Valid<Json<IDsReq>>` work through `axum_cloud_extra::axum_valid::Valid`.
- `api::QsQuery<T>` (backed by optional `serde_qs`, enabled by `api`) is the replacement for axum's `Query` when clients send repeated `key[]` or nested bracket keys. It is configured with form encoding, `max_depth(5)` and `DuplicateKeyBehavior::Error`; it deserializes only (no `Validate` bound) and implements `axum_valid::HasValidate`, so validation stays opt-in via `Valid<QsQuery<T>>`. Parse failures surface as `Error::QsQuery(serde_qs::Error)` → 400 plain text.
- `validator` is pinned to `0.20.0` because `axum-valid` 0.25 depends on `^0.20.0` (the Actix crate pinned the same version for `actix-web-validator`).
- axum itself is a `default-features = false` dependency; axum-valid's `basic` feature enables axum's `json`, `form` and `query` extractors. Tests use `tower::ServiceExt::oneshot` with `futures::executor::block_on` (no tokio runtime needed).
- When the `axum` feature is off, the crate has no axum dependency at all (`hyuuid` alone stays framework-free).

## Release

CI (`.github/workflows/ci.yml`) runs on PRs, pushes to `main`, and is called by the release workflow (`workflow_call`): lint (`make check`), tests (`make test`), MSRV 1.94, per-feature builds (`cargo hack check --each-feature` + `make test-features`) and the nightly docs build (`-D warnings`).

Release (`.github/workflows/release.yml`) runs on tags `v*` (and can be dispatched manually, though only tag refs publish) and follows the axum-cloud flow:
1. calls the CI workflow as the release gate;
2. verifies the tag equals both crate versions and the macros dependency version;
3. publishes to crates.io idempotently: if the main crate version is already published the job is a no-op; otherwise the macros crate is published only when missing, the sparse index is polled until the new version is visible, then the main crate is published (`--no-verify`). Already-published versions are skipped, so a partially completed release can be re-run;
4. creates a draft GitHub release with generated release notes (`contents: write`).

Bump versions manually in both `Cargo.toml`s and the macros dependency before tagging. `CRATES_IO_TOKEN` is a repository secret.
