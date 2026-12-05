# Shared by the release commands.

release_artifacts="$ROOT/target/release-artifacts"

fail() {
  echo "$0: $*" >&2
  exit 1
}

release_targets_read() {
  local argument target
  targets=()
  macos_server=""
  for argument in "$@"; do
    case "$argument" in
      web|macos) target="$argument" ;;
      # Arc's desktop runs its own server; desktop-only is the app alone
      desktop) target=macos; macos_server=yes ;;
      desktop-only) target=macos ;;
      help|-h|--help) help; exit 0 ;;
      --*) release_option_read "$argument"; continue ;;
      *) fail "unknown target '$argument'; see $0 --help" ;;
    esac
    release_target_selected "$target" || targets+=("$target")
  done
  if [ -z "${targets[*]-}" ]; then
    targets=(web)
  fi
}

release_target_selected() {
  [[ " ${targets[*]-} " == *" $1 "* ]]
}

macos_publish_options_check() {
  local destination="$1" tag="$2"
  if ! release_target_selected macos; then
    [ -z "$destination$tag" ] || fail "--publish-to and --tag require the macos target"
  elif [ "${destination:-github}" != github ]; then
    [ -z "$tag" ] || fail "--tag is only used when publishing to GitHub Releases"
  fi
}

release_version_is_valid() {
  [[ "$1" =~ ^[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.+-]+)?$ ]]
}

release_artifact_sha256() {
  shasum -a 256 < "$1" | cut -d ' ' -f 1
}

fly_app_read() {
  fly_app="$(fly_config_read app)"
  [[ "$fly_app" =~ ^[a-z0-9-]+$ ]] || fail "set a valid app name in fly.toml"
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
