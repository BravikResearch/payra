<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/payra-banner-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/payra-banner.png" />
  <img alt="Payra — Write now. Send right on time." src="docs/assets/payra-banner.png" />
</picture>

# Payra

Personal SMS scheduling for Bangladesh. Schedule messages ahead of time from the web UI or any MCP-compatible AI agent (`POST /mcp` with Personal Access Tokens), deliver through a pluggable SMS provider (Android SIM gateway or outbound HTTP SMS API via `SMS_PROVIDER`), and track statuses and analytics.

## Repository

- `ui/` — React, TypeScript, TanStack Start/Router/Query, BoardUI, Tailwind CSS (Bun)
- `server/` — Rust/Axum API (`payra`) and shared library facade (`src/lib.rs`) with SQLx and PostgreSQL 18
- `server/src/bin/sms_scheduler/` — Queue watcher, HTTP provider dispatcher / Android notifier, stuck-attempt recovery, and credit-expiry scheduler
- `android-gateway/` — Kotlin/Jetpack Compose SIM gateway app
- `compose.yaml` — Local PostgreSQL 18 service

## Local setup

See [Local development](docs/architecture.md#local-development) for environment variables, PostgreSQL migrations, Google OAuth setup, and run commands.

## Docs

| Guide | Purpose |
| --- | --- |
| [Architecture](docs/architecture.md) | Setup, module layout, deployment, and merge checklist |
| [System design](docs/system-design.md) | SMS lifecycle, credits, roadmap, and launch criteria |
| [API reference](docs/apis.md) | Browser, Personal Access Token, Remote MCP, and Android gateway endpoints |
| [Android gateway](docs/android-gateway.md) | Device setup, sending, and reporting |
| [Authentication](docs/auth.md) | Google login, browser-key sessions, and profiles |
