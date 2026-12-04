# Shared by bin/build and bin/deploy.

release_artifacts="$ROOT/target/release-artifacts"

fail() {
  echo "$0: $*" >&2
  exit 1
}

release_targets_read() {
  local argument target
  targets=()
  for argument in "$@"; do
    case "$argument" in
      web|macos) target="$argument" ;;
      desktop) target=macos ;;
      help|-h|--help) help; exit 0 ;;
      *) fail "unknown target '$argument'; see $0 --help" ;;
    esac
    case " ${targets[*]-} " in
      *" $target "*) ;;
      *) targets+=("$target") ;;
    esac
  done
  if [ "$#" -eq 0 ]; then
    targets=(web)
  fi
}

fly_config_read() {
  fly config show --local --config "$ROOT/fly.toml" |
    python3 -c '
import json, sys

value = json.load(sys.stdin)
for key in sys.argv[1:]:
    value = value.get(key, {})
if isinstance(value, str):
    print(value)
' "$@"
}
