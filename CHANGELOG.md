# Changelog

All notable changes to this project will be documented in this file.

## [0.2.13](https://github.com/rvben/proxctl/compare/v0.2.12...v0.2.13) - 2026-12-24

### Fixed

- warn when the order of applied firewall rules can change outcomes ([6a4748c](https://github.com/rvben/proxctl/commit/6a4748c6c320a5f451f66ac2a3a80e1f9322d092))
- do not add a firewall rule again for leaving enable out ([722b307](https://github.com/rvben/proxctl/commit/722b307fd63272de8141fa9e66aab71d9e318ba0))
- keep the rule order when applying new firewall rules ([cce4c81](https://github.com/rvben/proxctl/commit/cce4c816a22a76262c266be143bef58ca84e080e))
- restore every firewall rule that shares a comment ([972d501](https://github.com/rvben/proxctl/commit/972d501e1ac0ee7a692f3c87fa02a89f9f4495d8))

## [0.2.12](https://github.com/rvben/proxctl/compare/v0.2.11...v0.2.12) - 2026-12-24

### Fixed

- do not export or send a rule's derived ip version ([0a95e6d](https://github.com/rvben/proxctl/commit/0a95e6d528b0506e60bbd212095532b5a5c7aafc))
- leave a firewall rule that is already in place alone ([ef7e0d7](https://github.com/rvben/proxctl/commit/ef7e0d73c9b4b75385465190826ab57368d9a0f4))
- find a guest created earlier in the same apply ([ee09b7a](https://github.com/rvben/proxctl/commit/ee09b7a526f1609281df597ac79215e7c306e706))
- act on a guest where it is, not on the default node ([de15376](https://github.com/rvben/proxctl/commit/de15376e0ce7139623ce9cc9e8a1b9840c7c2e6f))
- create an exported guest without repeating its name ([25a0565](https://github.com/rvben/proxctl/commit/25a0565ec9eebb145f05977c9122a7f825e83da9))
- export YAML when redirected, and apply what --json writes ([d2d1fa4](https://github.com/rvben/proxctl/commit/d2d1fa4ad150d04c72a0bc4bbb326bd4efbbc6d4))
- create guests under the VMID the manifest names ([b501d7c](https://github.com/rvben/proxctl/commit/b501d7cc0e613ecec5813ff9eda15adae4efb7df))
- accept the string cluster/nextid answers with ([5d719bc](https://github.com/rvben/proxctl/commit/5d719bc3f2f062296236bebbbc801fcb909f33e0))

## [0.2.11](https://github.com/rvben/proxctl/compare/v0.2.10...v0.2.11) - 2026-09-27

### Fixed

- **deps**: update rustls to 0.23.45 for RUSTSEC-2026-0285 ([ab25f51](https://github.com/rvben/proxctl/commit/ab25f51bfcc069bbbdfa848de1302714b29caf18))
- **release**: use package version in dry runs ([0d2c8e7](https://github.com/rvben/proxctl/commit/0d2c8e72bab2953ce4ce7b6de0b9ec51a89c8512))
- **ci**: install pinned Rust components ([fd01582](https://github.com/rvben/proxctl/commit/fd01582d595a2695622d852054cfe3008701b71a))
- **release**: scope assets to the current tag ([8f5f850](https://github.com/rvben/proxctl/commit/8f5f8503ed6ff29fb7fe3053495f85ac8869306e))

## [0.2.9](https://github.com/rvben/proxctl/compare/v0.2.8...v0.2.9) - 2026-06-20

### Added

- **schema**: fill missing output_fields with descriptions ([2017202](https://github.com/rvben/proxctl/commit/2017202c356dece63985d075f78e7ee186d6fc21))

## [0.2.8](https://github.com/rvben/proxctl/compare/v0.2.7...v0.2.8) - 2026-06-11

### Added

- comply with clispec v0.2 schema shape and runtime requirements ([0c8d392](https://github.com/rvben/proxctl/commit/0c8d392b55e87afbf906dc03299be7b67e93fcdb))

### Fixed

- restore --json compat flag as hidden alias for --output json ([ba0ec45](https://github.com/rvben/proxctl/commit/ba0ec457ca11d453b52e137c340eb22b997dd26c))
- complete clispec v0.2 conformance to 100% ([a204e63](https://github.com/rvben/proxctl/commit/a204e63572463497ecbb49bc67b217ec16d2b2f7))

## [0.2.7](https://github.com/rvben/proxctl/compare/v0.2.6...v0.2.7) - 2026-04-03

## [0.2.6](https://github.com/rvben/proxctl/compare/v0.2.5...v0.2.6) - 2026-04-03

### Added

- add --limit, --offset, --fields to all list commands ([0ecd684](https://github.com/rvben/proxctl/commit/0ecd6844273d697dcc1f7247f26743d6ac8252af))

## [0.2.5](https://github.com/rvben/proxctl/compare/v0.2.4...v0.2.5) - 2026-04-03

### Added

- add error kinds to schema and structured JSON errors on stderr ([b46b7d6](https://github.com/rvben/proxctl/commit/b46b7d67d0a40412ffb90771e221e5dbf9b08f73))

## [0.2.4](https://github.com/rvben/proxctl/compare/v0.2.3...v0.2.4) - 2026-04-03

### Added

- **init**: add API docs URL, colored output, and next steps to config init ([53e3ca9](https://github.com/rvben/proxctl/commit/53e3ca91dfd0f448205afb8da4902ace2c98880f))

## [0.2.3](https://github.com/rvben/proxctl/compare/v0.2.2...v0.2.3) - 2026-04-03

## [0.2.2](https://github.com/rvben/proxctl/compare/v0.2.1...v0.2.2) - 2026-04-03

### Added

- **firewall**: add --iface and --macro flags to firewall add commands ([7533533](https://github.com/rvben/proxctl/commit/7533533da3bcc1e808cf3af5ffab6ca150d7a05b))

## [0.2.1](https://github.com/rvben/proxctl/compare/v0.2.0...v0.2.1) - 2026-03-28

### Added

- **container**: add --nameserver flag to container set command ([2cbdc9a](https://github.com/rvben/proxctl/commit/2cbdc9a421b3281731a48506cd3afb1f010752dd))
- **schema**: add metadata for apply and export commands ([b408baa](https://github.com/rvben/proxctl/commit/b408baa1c496af992bc4dd3d2da4611af5ce6b72))

## [0.2.0] - 2026-03-27

### Added
- Declarative `apply` command for Infrastructure as Code workflows
  - `proxctl apply -f manifest.yaml` converges resources to desired state
  - YAML manifests for VMs, containers, and firewall rules
  - Multi-document YAML and directory scanning (`-f dir/`)
  - Diff display showing config changes before applying
  - `--dry-run` for plan-only mode
  - `--json` for structured output
  - Idempotent: running twice produces "up to date"
  - Name-based resource resolution (auto-discovers VMID from name)
  - Optional `state: running|stopped` for power state management
  - Firewall rules matched by comment field for updates
- `export` command to generate apply-compatible manifests from existing resources
  - `proxctl export vm <ID|NAME>` or `--all` for bulk export
  - `proxctl export container <ID|NAME>` or `--all`
  - `proxctl export firewall <scope> [target]`
  - Config denylist filters noisy internal keys (digest, vmgenid, etc.)
  - `--full` flag to include all keys
  - `--include-state` to include power state
  - Round-trips cleanly: `export > apply --dry-run` produces noop
- Consistent table styling with bold headers and dimmed separators

### Fixed
- Column alignment for status text with color codes

## [0.1.2] - 2026-03-25

### Changed
- Table output styling improvements

## [0.1.1] - 2026-03-23

### Added
- Full VM command module: list, status, start, stop, shutdown, reboot, reset, suspend, resume, config, set, create, destroy, clone, migrate, template, resize, console, snapshots, guest agent, firewall, cloud-init
- Full container command module mirroring VM structure for LXC containers
- Node management: list, status, shutdown, reboot, start-all, stop-all, services, network, disks, syslog, apt, certificates
- Task management: list, status, log, stop, wait
- Storage management: list, status, content, download, create, update, delete
- Backup management: list, create, restore, schedule CRUD
- Cluster operations: status, resources, nextid, log, options, HA resources/status
- Firewall management: cluster/node rules, security groups, IP sets, aliases
- Access control: users, roles, ACL, API tokens
- Resource pool management: list, show, create, update, delete
- Ceph management: status, OSD, pools, monitors
- Raw API passthrough: get, post, put, delete
- Interactive config init with automatic API token creation (privsep=0)
- Config show command with token masking
- Auto-generated agent introspection schema (145 commands) with types, defaults, enums, and behavioral metadata
- CI/CD: GitHub Actions for lint/test and cross-platform release (Linux x86/arm, macOS x86/arm, Windows)
- Published to crates.io, PyPI, and GitHub Releases
- Hidden aliases: `qm` for `vm`, `ct` for `container`
- VMID-to-node auto-resolution via cluster resources cache
- Idempotent lifecycle commands (start on running = success)
- Destructive operations require --yes confirmation

### Fixed
- Token API path corrected from `/tokens/` to `/token/`
- API tokens created with privsep=0 to inherit user permissions

## [0.1.0] - 2026-03-23

### Added
- Initial release with core infrastructure
