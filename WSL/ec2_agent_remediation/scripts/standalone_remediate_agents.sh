#!/usr/bin/env bash
# Standalone host-side remediation script for CrowdStrike and Qualys.
#
# Modes:
#   --crowdstrike-only  Reinstall CrowdStrike only
#   --qualys-only       Reinstall Qualys only
#   --both              Reinstall both agents (default)
#
# Safety:
#   --dry-run           Print actions without making changes
#   --skip-confirm      Skip interactive confirmation
#   --non-interactive   No prompt, hard-fail behavior, no retry fallback
#   --summary-json      Write structured JSON run summary to a file
#
# CrowdStrike account profile selection:
#   --stateramp         Use StateRAMP CID

set -uo pipefail

SCRIPT_NAME="$(basename "$0")"
DRY_RUN=false
SKIP_CONFIRM=false
STATERAMP=false
NON_INTERACTIVE=false
SUMMARY_JSON_PATH=""
MODE="both"

HOST_ARCH=""
OS_ID=""
OS_VERSION=""

CS_NEXUS_API="https://nexus.udapp-appsec.us.amz.3mhis.net/service/rest/v1/search/assets"
CS_NEXUS_REPO="raw-us-east-1-hosted-secops-external-installers"
CS_NEXUS_GROUP_BASE="cs-falcon-agents-universal/linux"
CS_CID_STATERAMP="A3368F5EF8EB422D8D1EFFD4465B11A3-15"
CS_CID_COMMERCIAL="9785FF0D817B49B3B4B0D584B2D8BF23-B7"

QUALYS_ACTIVATION_ID="8bf67558-0bd1-4b2a-847b-4d5e8f15159f"
QUALYS_CUSTOMER_ID="6ee5d733-9e25-7597-8254-c36cfcfb4bed"
QUALYS_SERVER_URI="https://qagpublic.qg2.apps.qualys.com/CloudAgent/"
QUALYS_NEXUS_X86_64="https://nexus.udapp-appsec.us.amz.3mhis.net/repository/dsc-raw-us-east-1-hosted-pd/catdo/qualys/QualysCloudAgent_7.3.0-40_x86_64.rpm"
QUALYS_NEXUS_AARCH64="https://nexus.udapp-appsec.us.amz.3mhis.net/repository/dsc-raw-us-east-1-hosted-pd/catdo/qualys/QualysCloudAgent_6.1.1.11_ARM64.rpm"

QUALYS_DIRS=("/usr/local/qualys" "/etc/qualys" "/var/log/qualys")

log() {
  local level="$1"
  shift
  echo "[$(date '+%Y-%m-%d %H:%M:%S')] [$level] $*"
}

log_info() { log "INFO" "$@"; }
log_warn() { log "WARN" "$@"; }
log_error() { log "ERROR" "$@"; }

usage() {
  cat <<'EOF'
Usage:
  standalone_remediate_agents.sh [--crowdstrike-only | --qualys-only | --both] [OPTIONS]

Modes:
  --crowdstrike-only   Reinstall CrowdStrike only
  --qualys-only        Reinstall Qualys only
  --both               Reinstall both agents (default)

Options:
  --dry-run            Show actions only, do not change host
  --stateramp          Use StateRAMP CID for CrowdStrike (default: commercial CID)
  --skip-confirm       Run without confirmation prompt
  --non-interactive    No prompt, hard-fail behavior, no retry fallback
  --summary-json PATH  Write structured JSON summary to PATH
  -h, --help           Show this help message

Examples:
  sudo ./standalone_remediate_agents.sh --both
  sudo ./standalone_remediate_agents.sh --crowdstrike-only --stateramp
  sudo ./standalone_remediate_agents.sh --qualys-only --dry-run
  sudo ./standalone_remediate_agents.sh --both --non-interactive --summary-json /tmp/agent_summary.json
EOF
}

parse_args() {
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --crowdstrike-only)
        MODE="crowdstrike"
        shift
        ;;
      --qualys-only)
        MODE="qualys"
        shift
        ;;
      --both)
        MODE="both"
        shift
        ;;
      --dry-run)
        DRY_RUN=true
        shift
        ;;
      --stateramp)
        STATERAMP=true
        shift
        ;;
      --skip-confirm)
        SKIP_CONFIRM=true
        shift
        ;;
      --non-interactive)
        NON_INTERACTIVE=true
        SKIP_CONFIRM=true
        shift
        ;;
      --summary-json)
        SUMMARY_JSON_PATH="$2"
        shift 2
        ;;
      -h|--help)
        usage
        exit 0
        ;;
      *)
        log_error "Unknown argument: $1"
        usage
        exit 1
        ;;
    esac
  done

  if [[ -n "$SUMMARY_JSON_PATH" && "$SUMMARY_JSON_PATH" == -* ]]; then
    log_error "--summary-json requires a file path"
    exit 1
  fi
}

run_cmd() {
  if [[ "$DRY_RUN" == true ]]; then
    log_info "[DRY-RUN] $*"
    return 0
  fi

  log_info "Running: $*"
  "$@"
}

require_cmd() {
  local cmd="$1"
  if ! command -v "$cmd" >/dev/null 2>&1; then
    log_error "Required command not found: $cmd"
    exit 1
  fi
}

preflight() {
  if [[ "${EUID:-$(id -u)}" -ne 0 ]]; then
    log_error "Run as root (or with sudo)."
    exit 1
  fi

  if [[ ! -f /etc/os-release ]]; then
    log_error "Cannot determine OS: /etc/os-release not found"
    exit 1
  fi

  # shellcheck disable=SC1091
  . /etc/os-release
  OS_ID="$ID"
  OS_VERSION="$VERSION_ID"

  if [[ "$OS_ID" != "amzn" ]]; then
    log_error "Unsupported OS '$OS_ID'. This script supports Amazon Linux only."
    exit 1
  fi

  HOST_ARCH="$(uname -m)"
  case "$HOST_ARCH" in
    x86_64|aarch64) ;;
    *)
      log_error "Unsupported architecture '$HOST_ARCH'. Expected x86_64 or aarch64."
      exit 1
      ;;
  esac

  require_cmd curl
  require_cmd rpm
  require_cmd systemctl
  require_cmd python3

  log_info "Preflight complete: os=amzn $OS_VERSION arch=$HOST_ARCH mode=$MODE dry_run=$DRY_RUN non_interactive=$NON_INTERACTIVE"
}

confirm() {
  if [[ "$DRY_RUN" == true || "$SKIP_CONFIRM" == true ]]; then
    return 0
  fi

  read -r -p "Proceed with agent reinstall on this host? [y/N]: " reply
  case "$reply" in
    y|Y|yes|YES) ;;
    *)
      log_info "Aborted by user"
      exit 0
      ;;
  esac
}

cs_group_for_os_arch() {
  case "$OS_VERSION:$HOST_ARCH" in
    2:x86_64) echo "$CS_NEXUS_GROUP_BASE/AmazonLinux2" ;;
    2:aarch64) echo "$CS_NEXUS_GROUP_BASE/AmazonLinux2-arm64" ;;
    2023:x86_64) echo "$CS_NEXUS_GROUP_BASE/AmazonLinux2023" ;;
    2023:aarch64) echo "$CS_NEXUS_GROUP_BASE/AmazonLinux2023-arm64" ;;
    *)
      # Default to AL2 x86 path when OS release parsing is unusual.
      echo "$CS_NEXUS_GROUP_BASE/AmazonLinux2"
      ;;
  esac
}

extract_json_urls() {
  python3 -c 'import sys,json; data=json.load(sys.stdin); [print(i.get("downloadUrl","")) for i in data.get("items", []) if i.get("downloadUrl")]'
}

extract_continuation_token() {
  python3 -c 'import sys,json; data=json.load(sys.stdin); print(data.get("continuationToken") or "")'
}

cs_latest_rpm_url() {
  local group="$1"
  local query_hint
  local response
  local page_urls
  local all_urls=""
  local token=""

  query_hint="${group##*/}"

  while true; do
    if [[ -n "$token" ]]; then
      response=$(curl -fsSL --get "$CS_NEXUS_API" \
        --data-urlencode "repository=$CS_NEXUS_REPO" \
        --data-urlencode "q=$query_hint" \
        --data-urlencode "sort=version" \
        --data-urlencode "direction=desc" \
        --data-urlencode "continuationToken=$token") || return 1
    else
      response=$(curl -fsSL --get "$CS_NEXUS_API" \
        --data-urlencode "repository=$CS_NEXUS_REPO" \
        --data-urlencode "q=$query_hint" \
        --data-urlencode "sort=version" \
        --data-urlencode "direction=desc") || return 1
    fi

    page_urls=$(printf '%s' "$response" | extract_json_urls)
    if [[ -n "$page_urls" ]]; then
      all_urls+=$'\n'
      all_urls+="$page_urls"
    fi

    token=$(printf '%s' "$response" | extract_continuation_token)
    [[ -z "$token" ]] && break
  done

  printf '%s\n' "$all_urls" | grep -F "/$group/" | grep -E '\.rpm$' | sort -V | tail -1
}

remediate_crowdstrike() {
  local cid
  local group
  local rpm_url
  local rpm_file

  log_info "Starting CrowdStrike remediation"

  if [[ "$STATERAMP" == true ]]; then
    cid="$CS_CID_STATERAMP"
  else
    cid="$CS_CID_COMMERCIAL"
  fi

  group="$(cs_group_for_os_arch)"

  if [[ "$DRY_RUN" == true ]]; then
    log_info "[DRY-RUN] Would query Nexus for CrowdStrike group: $group"
    log_info "[DRY-RUN] Would stop and uninstall falcon-sensor"
    log_info "[DRY-RUN] Would install latest falcon-sensor RPM from Nexus and set CID"
    return 0
  fi

  rpm_url="$(cs_latest_rpm_url "$group")"
  if [[ -z "$rpm_url" ]]; then
    log_error "Unable to resolve CrowdStrike RPM URL for group '$group'"
    return 1
  fi

  log_info "CrowdStrike RPM: $rpm_url"
  rpm_file="/tmp/$(basename "$rpm_url")"

  run_cmd systemctl stop falcon-sensor || true
  run_cmd rpm -e falcon-sensor || true

  run_cmd curl -fSL --connect-timeout 30 --max-time 300 -o "$rpm_file" "$rpm_url" || return 1
  run_cmd rpm -qip "$rpm_file" || return 1
  run_cmd rpm -ivh "$rpm_file" || return 1
  run_cmd rm -f "$rpm_file" || true

  if [[ ! -x /opt/CrowdStrike/falconctl ]]; then
    log_error "falconctl not found after installation"
    return 1
  fi

  run_cmd /opt/CrowdStrike/falconctl -s -f --cid="$cid" || return 1
  run_cmd systemctl start falcon-sensor || return 1

  if ! systemctl is-active --quiet falcon-sensor; then
    log_error "falcon-sensor service is not active after reinstall"
    return 1
  fi

  /opt/CrowdStrike/falconctl -g --version || true
  /opt/CrowdStrike/falconctl -g --aid || true
  log_info "CrowdStrike remediation completed"
  return 0
}

qualys_rpm_for_arch() {
  case "$HOST_ARCH" in
    x86_64) echo "$QUALYS_NEXUS_X86_64" ;;
    aarch64) echo "$QUALYS_NEXUS_AARCH64" ;;
    *) return 1 ;;
  esac
}

remediate_qualys() {
  local rpm_url
  local rpm_file
  local file_size

  log_info "Starting Qualys remediation"

  rpm_url="$(qualys_rpm_for_arch)" || {
    log_error "No Qualys RPM configured for architecture '$HOST_ARCH'"
    return 1
  }

  rpm_file="/tmp/$(basename "$rpm_url")"

  if [[ "$DRY_RUN" == true ]]; then
    log_info "[DRY-RUN] Would stop and uninstall qualys-cloud-agent"
    log_info "[DRY-RUN] Would remove residual directories: ${QUALYS_DIRS[*]}"
    log_info "[DRY-RUN] Would download and install: $rpm_url"
    log_info "[DRY-RUN] Would activate Qualys agent"
    return 0
  fi

  run_cmd systemctl stop qualys-cloud-agent || true
  run_cmd pkill -9 -f qualys-cloud-agent || true
  run_cmd rpm -e qualys-cloud-agent || true

  for d in "${QUALYS_DIRS[@]}"; do
    if [[ -e "$d" ]]; then
      run_cmd rm -rf "$d" || return 1
    fi
  done

  run_cmd curl -fSL --connect-timeout 30 --max-time 300 -o "$rpm_file" "$rpm_url" || return 1

  file_size=$(stat -c%s "$rpm_file" 2>/dev/null || echo 0)
  if [[ "$file_size" -lt 1024 ]]; then
    log_error "Downloaded Qualys RPM appears invalid ($file_size bytes): $rpm_file"
    return 1
  fi

  run_cmd rpm -qip "$rpm_file" || return 1
  run_cmd rpm -ivh "$rpm_file" || return 1
  run_cmd rm -f "$rpm_file" || true

  if [[ ! -x /usr/local/qualys/cloud-agent/bin/qualys-cloud-agent.sh ]]; then
    log_error "Qualys activation binary not found after install"
    return 1
  fi

  run_cmd /usr/local/qualys/cloud-agent/bin/qualys-cloud-agent.sh \
    ActivationId="$QUALYS_ACTIVATION_ID" \
    CustomerId="$QUALYS_CUSTOMER_ID" \
    ServerUri="$QUALYS_SERVER_URI" || return 1

  run_cmd systemctl start qualys-cloud-agent || return 1

  if ! systemctl is-active --quiet qualys-cloud-agent; then
    if [[ "$NON_INTERACTIVE" == true ]]; then
      log_error "qualys-cloud-agent service is not active after reinstall"
      return 1
    fi

    log_warn "qualys-cloud-agent did not come up on first attempt; retrying"
    run_cmd systemctl restart qualys-cloud-agent || return 1
    sleep 5
    if ! systemctl is-active --quiet qualys-cloud-agent; then
      log_error "qualys-cloud-agent service is not active after reinstall"
      return 1
    fi
  fi

  rpm -qi qualys-cloud-agent | grep -E "^(Name|Version|Architecture)" || true
  log_info "Qualys remediation completed"
  return 0
}

write_json_summary() {
  local exit_code="$1"
  local cs_result="NOT_RUN"
  local ql_result="NOT_RUN"
  local ts
  local json

  case "$MODE" in
    crowdstrike)
      if [[ "$exit_code" -eq 0 ]]; then
        cs_result="SUCCESS"
      else
        cs_result="FAILED"
      fi
      ;;
    qualys)
      if [[ "$exit_code" -eq 0 ]]; then
        ql_result="SUCCESS"
      else
        ql_result="FAILED"
      fi
      ;;
    both)
      if [[ "$cs_rc" -eq 0 ]]; then
        cs_result="SUCCESS"
      else
        cs_result="FAILED"
      fi
      if [[ "$ql_rc" -eq 0 ]]; then
        ql_result="SUCCESS"
      else
        ql_result="FAILED"
      fi
      ;;
  esac

  ts="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  json=$(cat <<EOF
{
  "timestamp_utc": "$ts",
  "mode": "$MODE",
  "dry_run": $DRY_RUN,
  "stateramp": $STATERAMP,
  "non_interactive": $NON_INTERACTIVE,
  "crowdstrike_result": "$cs_result",
  "qualys_result": "$ql_result",
  "exit_code": $exit_code
}
EOF
)

  if [[ -n "$SUMMARY_JSON_PATH" ]]; then
    printf '%s\n' "$json" > "$SUMMARY_JSON_PATH"
    log_info "Summary JSON written: $SUMMARY_JSON_PATH"
  else
    log_info "Summary JSON:"
    printf '%s\n' "$json"
  fi
}

print_manual_verify_hint() {
  cat >&2 <<'EOF'
Manual verification commands:
  sudo systemctl status falcon-sensor
  sudo systemctl status qualys-cloud-agent
EOF
}

main() {
  local rc=0
  cs_rc=0
  ql_rc=0

  parse_args "$@"
  preflight
  confirm

  case "$MODE" in
    crowdstrike)
      remediate_crowdstrike || cs_rc=$?
      ;;
    qualys)
      remediate_qualys || ql_rc=$?
      ;;
    both)
      remediate_crowdstrike || cs_rc=$?
      if [[ "$NON_INTERACTIVE" == true && "$cs_rc" -ne 0 ]]; then
        rc=1
        write_json_summary "$rc"
        print_manual_verify_hint
        exit "$rc"
      fi
      remediate_qualys || ql_rc=$?
      ;;
  esac

  if [[ "$MODE" == "crowdstrike" || "$MODE" == "both" ]]; then
    if [[ "$cs_rc" -eq 0 ]]; then
      log_info "CrowdStrike result: SUCCESS"
    else
      log_error "CrowdStrike result: FAILED"
      rc=1
    fi
  fi

  if [[ "$MODE" == "qualys" || "$MODE" == "both" ]]; then
    if [[ "$ql_rc" -eq 0 ]]; then
      log_info "Qualys result: SUCCESS"
    else
      log_error "Qualys result: FAILED"
      rc=1
    fi
  fi

  write_json_summary "$rc"
  print_manual_verify_hint
  exit "$rc"
}

main "$@"
