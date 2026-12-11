# ASCIIFY

ASCIIFY is a planned native desktop studio for turning images and live video into ASCII art. The Rust engine will also be usable independently as a library.

The first development milestone is a deterministic CPU engine for static images. Later milestones add an interactive GPUI preview, display and window capture, webcams, optional GPU acceleration, richer rendering modes, and image and video export. Capture of games uses the operating system's display or window capture facilities where available. OBS Studio, Unreal Engine 5, and SDK integrations are future work.

The project is in Phase 0. This repository contains the design and implementation plan. Windows, macOS, and Linux are target platforms pending implementation and verification.

## Design documents

| Document | Scope |
| --- | --- |
| [Architecture](docs/ARCHITECTURE.md) | Workspace, component interfaces, frame ownership, and Studio |
| [Research](docs/RESEARCH.md) | Dependency evidence, licenses, and decisions still requiring experiments |
| [Rendering](docs/RENDERING.md) | CPU reference algorithm and optional GPU path |
| [Platform support](docs/PLATFORM_SUPPORT.md) | Native capture APIs, permissions, and compatibility checks |
| [Performance](docs/PERFORMANCE.md) | Measurement protocol, frame budgets, and acceptance thresholds |
| [Roadmap](docs/ROADMAP.md) | Phase scope and exit criteria |
| [Implementation plan](PLAN.md) | Current status and ordered work |
| [Contributor instructions](AGENTS.md) | Repository conventions and publication workflow |

ASCIIFY processes media on the user's device. Capture is explicit, identifies the active source, and can be stopped from Studio. The design includes no default telemetry. The project is distributed under the [MIT License](LICENSE).
