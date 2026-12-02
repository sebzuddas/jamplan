# Bullet Proof developer commands. One command per path (ENV-003): `just dev`.

# Recipes run in sh on Linux and macOS and in PowerShell on Windows.
set windows-shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]

tauri := if os_family() == "windows" { "app/node_modules/.bin/tauri.cmd" } else { "app/node_modules/.bin/tauri" }

default:
    @just --list

# Install front-end dependencies.
setup:
    npm --prefix app ci

# Start the dev store (PostGIS + TimescaleDB, bp_tsdata volume) and wait until it is healthy.
# It listens on 127.0.0.1:55432; set BP_DB_PORT to use another port (the app reads it too).
[doc("Start the dev store (PostGIS + TimescaleDB) on 127.0.0.1:55432 (BP_DB_PORT) and wait until healthy.")]
db-up:
    docker compose -f docker/compose.yml up -d --wait

# Build and start the RF engine container (Sionna RT, CPU unless compose.gpu.yml is added).
engines-up:
    mkdir -p ~/.local/share/bullet-proof/scenes
    docker compose -f docker/compose.yml --profile rf up -d --build --wait sionna

# Engine contract test: flat-ground radio map against the incoherent two-ray reference.
engines-test:
    python3 engines/sionna/tests/test_flat_ground.py

# Stop the RF engine container.
engines-down:
    docker compose -f docker/compose.yml --profile rf stop sionna

# Stop the dev store (data is kept).
db-down:
    docker compose -f docker/compose.yml down

# Run the desktop app in development mode. Set BP_OFFLINE=1 to disable all network access.
# On Linux, terminals that do not inherit the desktop session (e.g. VS Code's) lack
# WAYLAND_DISPLAY/DISPLAY, which makes GTK fail to start; fall back to the session's sockets then.
[unix]
[doc("Run the desktop app in development mode (BP_OFFLINE=1 disables network access).")]
dev: db-up
    #!/usr/bin/env bash
    set -euo pipefail
    if pid=$(pgrep -f 'app/node_modules/.bin/vite' | head -n1) && [ -n "$pid" ]; then
      echo "Another dev instance is running (Vite PID $pid, port 1420). Stop it first: kill $pid" >&2
      exit 1
    fi
    if [ "$(uname -s)" = Linux ] && [ -z "${WAYLAND_DISPLAY:-}" ] && [ -z "${DISPLAY:-}" ]; then
      export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
      sock=$(find "$XDG_RUNTIME_DIR" -maxdepth 1 -type s -name 'wayland-*' -printf '%f\n' 2>/dev/null | sort | head -n1)
      if [ -n "$sock" ]; then
        export WAYLAND_DISPLAY="$sock"; echo "no display in environment; using Wayland socket $sock"
      elif [ -S /tmp/.X11-unix/X0 ]; then
        export DISPLAY=:0; echo "no display in environment; using X11 :0"
      else
        echo "no display found: run from a desktop terminal" >&2; exit 1
      fi
    fi
    exec {{tauri}} dev

# Run the desktop app in development mode. Set BP_OFFLINE=1 to disable all network access.
[windows]
[doc("Run the desktop app in development mode (BP_OFFLINE=1 disables network access).")]
dev: db-up
    {{tauri}} dev

# Build the release bundle.
build:
    {{tauri}} build

# Rust tests (database smoke test included) and front-end type check.
test: db-up
    cargo test --workspace
    npm --prefix app run check

# Fast compile check without the database.
check:
    cargo check --workspace
    npm --prefix app run check
