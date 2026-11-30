# Bullet Proof developer commands. One command per path (ENV-003): `just dev`.

tauri := "app/node_modules/.bin/tauri"

default:
    @just --list

# Install front-end dependencies.
setup:
    npm --prefix app ci

# Start the PostGIS geodata cache (persists in the bp_pgdata volume) and wait until it is healthy.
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

# Stop PostGIS (data is kept).
db-down:
    docker compose -f docker/compose.yml down

# Run the desktop app in development mode. Set BP_OFFLINE=1 to disable all network access.
# Terminals that do not inherit the desktop session (e.g. VS Code's) lack WAYLAND_DISPLAY/DISPLAY,
# which makes GTK fail to start; fall back to the session's sockets in that case.
dev: db-up
    #!/usr/bin/env bash
    set -euo pipefail
    if pid=$(pgrep -f 'app/node_modules/.bin/vite' | head -n1) && [ -n "$pid" ]; then
      echo "Another dev instance is running (Vite PID $pid, port 1420). Stop it first: kill $pid" >&2
      exit 1
    fi
    export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
    if [ -z "${WAYLAND_DISPLAY:-}" ] && [ -z "${DISPLAY:-}" ]; then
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
