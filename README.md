<div align="center">
  <img src="assets/app-icon.png" alt="Atlas Terminal" width="96" height="96">
  <h1>Atlas Terminal</h1>
  <p><strong>A native, GPU-accelerated terminal for Windows, built with Rust and GPUI.</strong></p>
  <p>
    <a href="https://github.com/akrram0/atlas-terminal/releases/latest"><img src="https://img.shields.io/github/v/release/akrram0/atlas-terminal?style=flat-square&label=latest%20release&color=0ea5e9" alt="Latest release"></a>
    <a href="https://github.com/akrram0/atlas-terminal/actions/workflows/native.yml"><img src="https://img.shields.io/github/actions/workflow/status/akrram0/atlas-terminal/native.yml?branch=main&style=flat-square&label=build" alt="Build status"></a>
    <img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0ea5e9?style=flat-square&logo=windows&logoColor=white" alt="Windows 10 and 11">
    <img src="https://img.shields.io/badge/license-MIT-3da639?style=flat-square" alt="MIT License">
    <img src="https://img.shields.io/badge/built%20with-Rust-000000?style=flat-square&logo=rust&logoColor=white" alt="Built with Rust">
  </p>
</div>

## Overview

Atlas Terminal is a Windows terminal emulator built with Rust and GPUI. It renders natively through DirectX without Electron or a WebView runtime, and combines tabs, split panes, WSL and shell profile discovery, acrylic window styling, and a small set of command-line utilities in one package.

The distribution contains two binaries:

- `atlas-terminal.exe` — the desktop terminal application.
- `atlas.exe` — the command-line companion; run `atlas tools` to list its utilities.

Atlas Terminal requires Windows 10 or 11 (64-bit).

## <img src="https://api.iconify.design/lucide/download.svg?color=%230ea5e9&width=20" width="20" height="20" alt=""> Install

Download the latest stable release from the [Releases page](https://github.com/akrram0/atlas-terminal/releases/latest).

| Package | File | Details |
| :--- | :--- | :--- |
| **Installer** | `AtlasTerminal-Setup-<version>.exe` | Per-user install with no administrator prompt. Creates a Start Menu shortcut and offers optional desktop shortcut, PATH entry, and Explorer context-menu integration. |
| **Portable** | `atlas-terminal-windows-x64.zip` | Zero-install archive. Extract and run `atlas-terminal.exe`; includes `atlas.exe`, application assets, license, and documentation. |

Every release includes SHA-256 checksum files for both packages. Stable releases are published as normal GitHub releases; rolling cloud builds are published separately as the `preview` pre-release. The update channel can be changed in **Settings → Updates**.

## <img src="https://api.iconify.design/lucide/layout-grid.svg?color=%230ea5e9&width=20" width="20" height="20" alt=""> Features

### Rendering and appearance

- **DirectX rendering** — Native GPU-accelerated text rendering through GPUI, with no WebView or Electron runtime.
- **Acrylic glass** — Windows 10/11 acrylic blur, pure glass mode, and configurable background opacity.
- **Themes** — Built-in dark and light themes, including Tokyo Night, Nord, Catppuccin, Gruvbox, Dracula, Solarized, and Rosé Pine.
- **Vector box drawing** — Hardware-accelerated glyphs for box-drawing characters and Powerline symbols, avoiding seams and jagged prompt lines.
- **Inline graphics** — iTerm2 OSC 1337 images and `fastfetch` system logos rendered directly in the scrollback buffer.

### Layout and navigation

- **Tabs and splits** — Vertical and horizontal panes, keyboard navigation, pane resizing, and single-pane maximize.
- **Three layout modes** — Top bar, vertical sidebar, or borderless chrome.
- **Command palette** (`Ctrl+K`) — Fuzzy search for themes, shells, layouts, and terminal actions.
- **In-buffer search** (`Ctrl+F`) — Live highlighting, match navigation, and viewport auto-scrolling.
- **Interactive scrollbars** — Draggable scrollbars with track paging, keyboard navigation, and always/auto/hidden visibility modes.

### Shell and workflow

- **Profiles and WSL** — Automatic discovery of installed shells, WSL distributions, and developer CLI tools. Visible profiles can be imported from Windows Terminal's `settings.json`.
- **Per-profile startup directories** — Configure Home, Current Directory, or a custom folder per shell, WSL distribution, or CLI profile.
- **Ghost suggestions** — Inline suggestions for Windows commands and directories. Automatically disabled in WSL and SSH sessions.
- **Clickable paths and links** — `Ctrl+Click` opens file paths at the matching line in your editor and launches URLs in your browser. `Ctrl+Shift+U` opens the screen link picker.
- **Command notifications** — Native Windows notifications when long-running commands finish while the window is unfocused.
- **Pixel art companions** — Optional animated sprites for the top bar, with support for custom GIF, PNG, and 24×24 JSON sprites.

## <img src="https://api.iconify.design/lucide/keyboard.svg?color=%230ea5e9&width=20" width="20" height="20" alt=""> Keyboard shortcuts

### Tabs and panes

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+Shift+N` | Open a new window |
| `Ctrl+T` | Open a new tab with the default shell profile |
| `Ctrl+W` / `Alt+W` | Close active pane / tab |
| `Alt+Enter` | Split pane vertically (side by side) |
| `Alt+D` | Split pane horizontally (top and bottom) |
| `Alt+Space` | Toggle split orientation |
| `Alt+Arrows` / `Alt+H J K L` | Move focus between panes |
| `Alt+Shift+Arrows` | Resize the active pane |
| `Alt+Z` | Maximize or restore the active pane |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+1` … `Ctrl+9` | Jump to tab 1–9 |
| `Ctrl+B` | Toggle sidebar / top tab bar |

### Navigation and actions

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+K` / `Ctrl+Shift+P` | Open command palette / shell switcher |
| `Ctrl+F` | Find in terminal buffer |
| `Ctrl+,` | Open Settings |
| `Esc` | Close Settings, search, or palette |
| `Ctrl+Click` | Open URL or jump to code in editor |
| `Ctrl+Shift+U` | Open keyboard link picker |
| `Alt+T` / `Alt+Shift+T` | Next / previous theme |
| `Ctrl+Shift+L` | Toggle dark / light mode |
| `Ctrl+Shift+C` / `Ctrl+Shift+V` | Copy / paste |
| `Ctrl+Shift+K` | Clear scrollback |
| `Shift+PageUp` / `Shift+PageDown` | Scroll one page up / down |
| `Ctrl+Shift+Home` / `Ctrl+Shift+End` | Scroll to top / bottom |
| `F11` | Toggle borderless fullscreen |
| `Ctrl+Shift+1` … `Ctrl+Shift+6` | Quick launch PowerShell / WSL / CMD / Git Bash / OpenCode / Antigravity |

## <img src="https://api.iconify.design/lucide/settings-2.svg?color=%230ea5e9&width=20" width="20" height="20" alt=""> Configuration

Most options are available in **Settings** (`Ctrl+,`). The same options can be edited directly in:

```text
%USERPROFILE%\.config\atlas\settings.json
```

Notable settings:

- **Default shell** — `powershell`, `wsl`, `cmd`, `gitbash`, or a custom executable path.
- **Per-profile startup directory** — In **Settings → General → Per-Profile Startup Directory**, choose a shell, WSL distribution, or CLI profile and select **Home**, **Current Directory**, or **Custom Folder**. Each profile stores its own `profile_start_directories` entry. For WSL, **Home** starts in the Linux user's `$HOME`, and **Custom Folder** accepts Linux paths or Windows paths converted to `/mnt/...`. Explicit CLI folder arguments and **Restore Session** take precedence; split panes inherit the active pane's directory.
- **Typography** — Monospace font family, font size, line height, cursor shape, and cursor animations.
- **Appearance** — Acrylic blur, background opacity (0.0–1.0), theme mode, and tab bar position (`top`, `sidebar`, or `borderless`).
- **Ghost suggestions** — Inline ghost suggestions can be disabled in **Settings → General**. **Accept Ghost Text with Tab** is off by default so `Tab` reaches the shell's native completion; `Right Arrow` and `End` still accept suggestions.
- **Profiles and imports** — **Settings → General → Import from Windows Terminal** imports visible profiles from Windows Terminal's `settings.json`. Entries added by hand to `%APPDATA%\AtlasTerminal\profile.json` (shells, tools, WSL distributions, or `custom_profiles`) are preserved across environment rescans and menu verification; entries created by discovery are refreshed or pruned when tools are uninstalled.
- **Scrollbar** — Visibility mode: `always`, `auto`, or `hidden`.
- **Default editor** — Editor launched by `Ctrl+Click` file jumps (`code`, `zed`, `cursor`, or another configured command).
- **Updates** — Update channel (Stable by default on release builds, with Preview as an opt-in) and automatic check interval.

## <img src="https://api.iconify.design/lucide/square-terminal.svg?color=%230ea5e9&width=20" width="20" height="20" alt=""> Command-line tools

The bundled `atlas` command provides a set of lightweight utilities:

| Command | Purpose |
| :--- | :--- |
| `atlas port 3000` | Inspect listeners on a port; `atlas port 3000 -k` terminates the listener. |
| `atlas jwt <token>` | Decode and inspect a JSON Web Token offline. |
| `atlas qr "https://github.com"` | Render a QR code in the terminal. |
| `atlas bench` | Run the terminal throughput benchmark. |
| `atlas img photo.png` | Display an image inline in the terminal. |

Run `atlas tools` for the complete list of commands, including network, JSON, hashing, diff, and process utilities.

## <img src="https://api.iconify.design/lucide/hammer.svg?color=%230ea5e9&width=20" width="20" height="20" alt=""> Build from source

### Prerequisites

- Windows 10 or 11 (64-bit)
- Rust toolchain (`x86_64-pc-windows-msvc`) installed with [rustup](https://rustup.rs/)
- Git

### Build

```powershell
git clone https://github.com/akrram0/atlas-terminal.git
cd atlas-terminal
cargo run --release
```

Release binaries are written to `target\release\atlas-terminal.exe` and `target\release\atlas.exe`.

## <img src="https://api.iconify.design/lucide/scale.svg?color=%230ea5e9&width=20" width="20" height="20" alt=""> License

Atlas Terminal is open-source software available under the [MIT License](LICENSE).
