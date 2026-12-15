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

## [0.1.12] - 2026-12-15

### Added

- CI tests for BF Runtime and Thrift, including packet forwarding on the Tofino and Tofino 2 software models.
- Dependabot updates for Cargo and GitHub Actions, auto-merged into `dev` when CI passes.
- Monthly release pull requests from `dev` to `main`, and automatic patch releases when they are merged.

### Fixed

- Reject values that exceed the declared bit width of BF Runtime fields, including non-byte-aligned fields such as 9-bit ports.
- Return errors for missing P4 program names, unreadable pipeline files, invalid pipeline metadata and unknown actions.
- Return errors for empty read streams and incomplete table entries while preserving stream draining and valid empty table reads.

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
