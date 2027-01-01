# Changelog

All notable changes to this project are documented in this file. The format is
based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the
project follows [Semantic Versioning](https://semver.org/).

Add entries for your change under `## [Unreleased]`, grouped by `### Added`,
`### Changed`, `### Deprecated`, `### Removed`, `### Fixed` or `### Security`.
Dependabot updates are recorded automatically under `### Dependencies` and
`### CI`. The release automation turns `Unreleased` into the next version; see
[.github/RELEASING.md](.github/RELEASING.md). Versions before 0.1.8 were
published without release notes.

## [Unreleased]

## [0.1.14] - 2027-01-01

- Maintenance release without user-facing changes.

## [0.1.13] - 2026-12-15

### Fixed

- Restore packet generator buffer writes on Tofino and Tofino 2. Version 0.1.12 incorrectly applied the 8-bit element width to the entire packet.

## [0.1.12] - 2026-12-15

### Added

- CI tests for BF Runtime and Thrift, including packet forwarding on the Tofino and Tofino 2 software models.
- Dependabot updates for Cargo and GitHub Actions, auto-merged into `dev` when CI passes.
- Monthly release pull requests from `dev` to `main`, and automatic patch releases when they are merged.

### Fixed

- Reject values that exceed the declared bit width of BF Runtime fields, including non-byte-aligned fields such as 9-bit ports.
- Return errors for missing P4 program names, unreadable pipeline files, invalid pipeline metadata and unknown actions.
- Return errors for empty read streams and incomplete table entries while preserving stream draining and valid empty table reads.

### Dependencies

- Bump `thrift` from 0.23.0 to 0.25.0 ([#17](https://github.com/uni-tue-kn/rbfrt/pull/17))
- Bump `tonic` and `tonic-prost` from 0.14.6 to 0.14.10
- Bump `prost` and `prost-types` from 0.14.4 to 0.14.6
- Bump `tokio` from 1.52.3 to 1.54.2
- Bump `serde` from 1.0.228 to 1.0.230
- Bump `serde_json` from 1.0.150 to 1.0.157
- Bump `thiserror` from 2.0.18 to 2.0.21
- Bump `log` from 0.4.33 to 0.4.35
- Bump `tokio-stream` from 0.1.18 to 0.1.19
- Bump `crossbeam-channel` from 0.5.16 to 0.5.17
- Bump `futures-core` from 0.3.32 to 0.3.34
- Bump the build dependencies `tonic-prost-build` from 0.14.6 to 0.14.10 and `prost-build` from 0.14.4 to 0.14.6
- `Cargo.lock` is now committed, so CI and Dependabot work with the same resolved versions.

### CI

- Bump `actions/checkout` from 4 to 7 ([#18](https://github.com/uni-tue-kn/rbfrt/pull/18))
- Use Dependabot's default Cargo strategy, enforce the lockfile in CI and update rbfrt's locked version during release preparation.

## [0.1.11] - 2026-07-10

### Changed

- Refactor `SwitchConnectionBuilder` to improve gRPC connection handling and increase the header list size limit.
- Refactor data encoding in `BFRTTableObject` and improve error handling in `RBFRTError`.

### Fixed

- Update the default entry flag in `TableEntry` to use the request's `is_default` method.
- Improve error handling in `SwitchConnection` by reporting subscription failures as errors instead of panicking.

### Dependencies

- Updated dependencies.

## [0.1.10] - 2026-04-22

### Added

- Port status getter for the port manager.

### Changed

- Increase the `bf_client` buffer size to 32M.

### Dependencies

- Updated dependencies.

## [0.1.9] - 2026-03-06

### Added

- Thrift API client support (optional `thrift-support` feature).

### Fixed

- Fix CPU ports not being detected by the port manager ([a050bca](https://github.com/uni-tue-kn/rbfrt/commit/a050bca142a614dad99c0484318de7e62a2bcac1)).

## [0.1.8] - 2025-11-25

### Added

- Optional `n_lanes` parameter for port requests, which is required to configure port channels such as 4x100G.
- 200G port speed option.

### Removed

- 20G port speed, since Tofino does not support it.

### Dependencies

- Updated dependencies.

### CI

- Publish to crates.io from CI.
