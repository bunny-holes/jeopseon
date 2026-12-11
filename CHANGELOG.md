# Changelog

Every release of jeopseon, newest first, with one tag each, `vX.Y.Z`. The form is
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the versions are
[Semantic Versioning](https://semver.org/spec/v2.0.0.html): before 1.0, a minor release may break what an app wrote, and
says so here with how to move.

## [Unreleased]

## [0.1.0] - 2026-12-11

### Added

- `discovery`, behind the feature of that name: service discovery over mDNS, wrapping `mdns-sd` 0.22, a Rust
  implementation of mDNS and DNS-SD. (#2)
  - `Advertiser::start(&ServiceType, &Service)` tells the network about a service (its instance name, port and TXT
    properties) with this host's addresses, until it is dropped; the drop sends a goodbye.
  - `Browser::start(&ServiceType)` finds the services of that type and sends `Event::Appeared`, `Event::Changed` and
    `Event::Gone` over a `std::sync::mpsc` channel, from a thread of its own.
  - `ServiceType`, `InstanceName` and `Txt` keep the rules of DNS-SD. A record heard that breaks them, has port 0 or
    has no address to connect to is dropped.

[Unreleased]: https://github.com/bunny-holes/jeopseon/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/bunny-holes/jeopseon/releases/tag/v0.1.0
