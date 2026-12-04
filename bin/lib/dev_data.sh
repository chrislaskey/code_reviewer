#!/usr/bin/env bash
#
# Names where the dev Tauri app keeps its data, for bin/dev and bin/reset.
#
#   dev_data.sh root   <app data directory>/dev, inside the installed
#                      app's own, so deleting the identifier's folder in
#                      Application Support removes both. A debug build
#                      uses it by itself, see tauri/src/dev_directories.rs,
#                      which a test keeps equal to this.
#   dev_data.sh dir    where this checkout's dev app keeps its databases:
#                      DATA_DIR when set; else root/worktrees/<name> in a
#                      git worktree, so worktrees stay apart; else root.

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
IDENTIFIER="$(sed -n 's/^ *"identifier": *"\([^"]*\)".*/\1/p' "$ROOT/tauri/tauri.conf.json" | head -n 1)"
[ -n "$IDENTIFIER" ] || { echo "error: no identifier in tauri/tauri.conf.json" >&2; exit 1; }

case "$(uname)" in
  Darwin) APP_DATA_HOME="$HOME/Library/Application Support" ;;
  *) APP_DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}" ;;
esac
DEV_ROOT="$APP_DATA_HOME/$IDENTIFIER/dev"

in_worktree() {
  [ "$(git -C "$ROOT" rev-parse --git-dir)" != "$(git -C "$ROOT" rev-parse --git-common-dir)" ]
}

case "${1:-}" in
  root) echo "$DEV_ROOT" ;;
  dir)
    if [ -n "${DATA_DIR:-}" ]; then
      echo "$DATA_DIR"
    elif in_worktree; then
      echo "$DEV_ROOT/worktrees/$(basename "$ROOT")"
    else
      echo "$DEV_ROOT"
    fi
    ;;
  *) echo "usage: $0 root|dir" >&2; exit 2 ;;
esac
