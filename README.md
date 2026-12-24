<div align="center">

# SPEKTR

### The Dev Cleaner 🧹

**Mission Control for your Disk Space.** _A blazing-fast, TUI-based artifact cleaner for developers._

[![License](https://img.shields.io/badge/License-MIT-blue.svg)](https://opensource.org/licenses/MIT)
[![CI](https://github.com/jcyrus/spektr/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/jcyrus/spektr/actions/workflows/ci.yml)
[![Release](https://github.com/jcyrus/spektr/actions/workflows/release.yml/badge.svg)](https://github.com/jcyrus/spektr/actions/workflows/release.yml)
[![Version](https://img.shields.io/github/v/release/jcyrus/spektr)](https://github.com/jcyrus/spektr/releases)
![Platform](https://img.shields.io/badge/platform-macos%20|%20linux%20|%20windows-lightgrey)

[Installation](#installation) • [Usage](#usage) • [Features](#features) • [Contributing](#contributing)

</div>

---

## ⚡ What is SPEKTR?

SPEKTR is a precision instrument for your terminal. It recursively scans your development workspaces to identify heavy build artifacts (`node_modules`, `target`, `build`, etc.) and lets you "jettison" gigabytes of digital waste in seconds.

Built in **Rust** 🦀, it is multi-threaded, memory-safe, and designed to handle monorepos with 50,000+ folders without breaking a sweat.

## 🚀 Features

- **Blazing Fast Scans:** Powered by `jwalk` for parallel directory traversal. Scans gigabytes in milliseconds.
- **Mission Control TUI:** A clean interface built with `ratatui`, topped with a live root-device storage bar showing used, free, and selected reclaimable space.
- **Smart Detection:** Context-aware scanning (only deletes `node_modules` if `package.json` exists).
- **Safety First:** Confirmation modals prevent accidental nukes, and `--dry-run` lets you preview cleanup without deleting any files.

> [!CAUTION] > **Use responsibly.** Running this tool on your root directory (`/` or `C:\`) is NOT recommended. While SPEKTR detects projects safely, accidental deletion of critical system files is always a risk with any cleaning tool. Stick to your development workspaces (e.g., `~/code`, `~/projects`).

- **Developer Focused:** Filter by project type (Node, Rust, Flutter, Android).
- **Deep Clean:** Handles nested monorepos and workspaces with ease.

## 📦 Installation

### ⚡ Quick Install (Recommended)

**macOS / Linux:**

```bash
curl -sL https://raw.githubusercontent.com/jcyrus/spektr/main/install.sh | bash

```

**Windows (PowerShell):**

```powershell
irm https://raw.githubusercontent.com/jcyrus/spektr/main/install.ps1 | iex

```

### Package Managers

**Homebrew:**

```bash
brew tap jcyrus/tap
brew install spektr

```

**Scoop (Windows):**

```bash
scoop bucket add jcyrus https://github.com/jcyrus/scoop-bucket
scoop install spektr

```

### From Source (Rust)

```bash
git clone https://github.com/jcyrus/spektr
cd spektr
cargo install --path .

```

## 🛠 Usage

### Interactive Mode (The Dashboard)

This scans the current directory recursively.

```bash
spektr

```

Scan a specific workspace:

```bash
spektr ~/code/work

```

### Dry-Run Mode

Preview cleanup in the interactive TUI without deleting any files:

```bash
spektr --dry-run
spektr --dry-run ~/code/work
```

### Scan-Only Mode (Headless)

Good for quick checks or CI environments.

```bash
spektr --mode scan ~/code/work

```

### Storage Explorer

Browse a directory tree by size, largest first, and drill into whatever is heavy:

```bash
spektr analyze
spektr analyze ~/code
```

Percentages are relative to the directory you are currently in, so they rebase
as you descend. Sizes are the space actually allocated on disk, matching `du`
and Finder rather than the smaller logical byte count.

| Key | Action |
| --- | --- |
| `↑` / `↓` | Move between entries |
| `→` | Open the highlighted directory (or expand `Other`) |
| `←` | Back to the parent directory |
| `q` / `Esc` | Quit |

The explorer is read-only: it never deletes anything.

## ⌨️ Keyboard Shortcuts

| Key         | Action                                          |
| ----------- | ----------------------------------------------- |
| `↑` / `↓`   | Navigate project list                           |
| `→`         | **Open project** — break its size down by folder |
| `←`         | Back out of a folder, then back to the list     |
| `Space`     | Toggle selection for deletion                   |
| `Enter`     | **Trigger Cleanup** (Opens Confirmation)        |
| `f`         | **Filter** (Cycle: All → Node → Rust → Flutter) |
| `s`         | **Sort** (Cycle: Size ↓ → Size ↑ → Name)        |
| `Tab`       | Switch between list and tree view               |
| `q` / `Esc` | Quit (inside a project, returns to the list)    |

Projects are listed largest first, each with a bar showing its share of the
total reclaimable space. Press `→` on any project to see which folders inside
it hold the bytes — the same bars, rebased to that folder — and keep pressing
`→` to go deeper. This view is read-only; nothing is deleted while browsing.

## 🎯 Supported Stacks

SPEKTR currently supports detection and cleaning for:

| Stack          | Marker File    | Targets Cleaned                          |
| -------------- | -------------- | ---------------------------------------- |
| **Node.js** 📦 | `package.json` | `node_modules`, `.next`, `dist`, `build` |
| **Rust** 🦀    | `Cargo.toml`   | `target/`                                |
| **Flutter** 💙 | `pubspec.yaml` | `build/`, `.dart_tool/`                  |
| **Android** 🤖 | `build.gradle` | `app/build/`, `.gradle/`                 |

_> More stacks (Python, Docker, Go) are on the roadmap — see [CHANGELOG.md](CHANGELOG.md)._

## 📊 Performance Benchmarks

Tested on a MacBook Pro (M3 Max) scanning `~/code`:

- **Projects Scanned:** 48,699
- **Time to Scan:** < 800ms
- **Space Reclaimed:** 69.78 GB
- **UI Responsiveness:** 60 FPS (Pagination enabled for large lists)

## 🤝 Contributing

We welcome contributions! Please see our [Contributing Guide](CONTRIBUTING.md) for details on:

- Code of Conduct
- Development setup
- Pull request process
- Adding new cleaning strategies
- Coding standards

To add a new language strategy (e.g., Python), see the "Adding New Cleaning Strategies" section in the guide.

## 📜 Changelog

See [CHANGELOG.md](CHANGELOG.md) for a detailed history of changes and releases.

## 📄 License

MIT © [JCyrus](https://github.com/jcyrus)

See [LICENSE](LICENSE) for full details.
