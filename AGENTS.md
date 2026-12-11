# Working on ASCIIFY

- Follow [PLAN.md](PLAN.md) and the phase gates in the [roadmap](docs/ROADMAP.md). Obtain explicit project-owner approval before starting Phase 1. Phase 0 authorizes publication of the design and repository setup.
- Write source, comments, documentation, commit messages, issue text, and UI strings in English. Use Russian in direct conversation with the project owner.
- Keep the CPU reference independent of GPUI, capture libraries, and GPU APIs. Preserve deterministic fixtures for CPU/GPU comparison. Document public APIs and use typed errors for invalid input, unsupported capabilities, and recoverable failures.
- Use bounded queues and explicit capture cancellation. Treat permissions, active sources, and device release as user-visible behavior. Keep media local and telemetry disabled by default. Use synthetic or redistributable fixtures.
- Justify dependencies and feature flags. Record source evidence for GPUI or OS APIs. Verify platforms and performance before making support claims.
- Prefer the codebase-memory-mcp graph for Rust discovery. Index the repository if needed, then use `search_graph`, `trace_path`, `get_code_snippet`, `query_graph`, and `get_architecture`. Use text search for literals, configuration, and gaps in graph coverage.
- Review each diff and run relevant checks before committing. Once the Cargo workspace exists, use Rustfmt, Clippy, tests, and a locked workspace build. Commit `Cargo.lock` for the application workspace. Check Phase 0 documentation links and workflow syntax.
- Use atomic Conventional Commits and a verified Codex `Co-authored-by` trailer. Preserve the owner's Git identity and global settings. Use a public-safe commit email when publishing. Push verified commits to GitHub without force-pushing, rewriting published history, or deleting branches without approval.
- Keep GitHub Issues and milestones aligned with [PLAN.md](PLAN.md). Link evidence and check off only verified work. Keep secrets, personal data, machine-specific configurations, captures, and build artifacts out of commits.
