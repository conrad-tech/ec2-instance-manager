#!/usr/bin/env bash
# ec2.fix-duplicate-uuid.sh
#
# Detect secondary disks whose XFS UUID or vfat (ESP) volume ID duplicates the
# running root disk's, and regenerate the IDs on the secondary disk only.
#
# Why: AMI-derived volumes share the same XFS UUID and ESP ID. If two such
# volumes are attached to one host, root=UUID=... on the kernel command line can
# resolve to the wrong disk on boot (no modules for the new kernel, no network).
#
# Usage:
#   sudo ./ec2.fix-duplicate-uuid.sh           # dry run (default): report only
#   sudo ./ec2.fix-duplicate-uuid.sh --apply   # regenerate duplicate IDs
#
# Safety:
#   - Never touches the disk that holds / or any mounted partition.
#   - Dry run by default.
#   - XFS log is replayed with a mount/umount before xfs_admin -U generate.
set -euo pipefail

APPLY=0
case "${1:-}" in
  --apply) APPLY=1 ;;
  "" ) ;;
  -h|--help) sed -n '2,17p' "$0"; exit 0 ;;
  *) echo "Unknown argument: $1 (use --apply or no arguments)" >&2; exit 2 ;;
esac

if [[ $EUID -ne 0 ]]; then
  echo "Run as root (sudo)." >&2
  exit 1
fi

for cmd in lsblk findmnt blkid xfs_admin mount umount; do
  command -v "$cmd" >/dev/null || { echo "Missing required command: $cmd" >&2; exit 1; }
done

root_src=$(findmnt -no SOURCE /)
root_disk=$(lsblk -no PKNAME "$root_src" | head -n1)
if [[ -z "$root_disk" ]]; then
  echo "Could not determine the root disk from $root_src" >&2
  exit 1
fi

root_uuid=$(blkid -s UUID -o value "$root_src")
esp_src=$(findmnt -no SOURCE /boot/efi 2>/dev/null || true)
esp_uuid=""
[[ -n "$esp_src" ]] && esp_uuid=$(blkid -s UUID -o value "$esp_src")

echo "Root partition : $root_src (disk: /dev/$root_disk) UUID=$root_uuid"
echo "ESP partition  : ${esp_src:-none} ID=${esp_uuid:-n/a}"
echo "Mode           : $([[ $APPLY -eq 1 ]] && echo APPLY || echo DRY-RUN)"
echo

new_vfat_id() {
  local id
  id=$(head -c4 /dev/urandom | od -An -tx1 | tr -d ' \n' | tr 'a-f' 'A-F')
  echo "$id"
}

found=0
changed=0
failed=0
mtools_checked=0

while read -r name; do
  dev="/dev/$name"
  [[ "$name" == "$root_disk"* ]] && continue   # skip the root disk and its partitions
  [[ "$dev" == "$root_src" || "$dev" == "$esp_src" ]] && continue

  fstype=$(blkid -s TYPE -o value "$dev" 2>/dev/null || true)
  uuid=$(blkid -s UUID -o value "$dev" 2>/dev/null || true)
  [[ -z "$fstype" || -z "$uuid" ]] && continue

  dup=0
  [[ "$fstype" == "xfs" && "$uuid" == "$root_uuid" ]] && dup=1
  [[ "$fstype" == "vfat" && -n "$esp_uuid" && "$uuid" == "$esp_uuid" ]] && dup=1
  [[ $dup -eq 0 ]] && continue

  found=$((found + 1))
  echo "DUPLICATE: $dev ($fstype) UUID=$uuid"

  if findmnt -S "$dev" >/dev/null 2>&1; then
    echo "  SKIP: $dev is mounted. Unmount it first."
    failed=$((failed + 1))
    continue
  fi

  if [[ $APPLY -ne 1 ]]; then
    echo "  would regenerate (re-run with --apply)"
    continue
  fi

  if [[ "$fstype" == "xfs" ]]; then
    tmp=$(mktemp -d)
    # replay the XFS log; nouuid is needed while the UUID still matches the root
    if mount -o nouuid "$dev" "$tmp" && umount "$tmp"; then
      rmdir "$tmp"
    else
      rmdir "$tmp" 2>/dev/null || true
      echo "  FAIL: could not mount/unmount $dev to replay the log" >&2
      failed=$((failed + 1))
      continue
    fi
    if xfs_admin -U generate "$dev"; then
      changed=$((changed + 1))
    else
      echo "  FAIL: xfs_admin -U generate failed on $dev" >&2
      failed=$((failed + 1))
    fi
  else
    if [[ $mtools_checked -eq 0 ]]; then
      command -v mlabel >/dev/null || dnf install -y mtools || {
        echo "  FAIL: could not install mtools (needed to relabel $dev)" >&2
        failed=$((failed + 1))
        continue
      }
      mtools_checked=1
    fi
    new_id=$(new_vfat_id)
    # MTOOLS_SKIP_CHECK silences the "Hidden (2048) does not match sectors (63)" warning
    if MTOOLS_SKIP_CHECK=1 mlabel -N "$new_id" -i "$dev" :: ; then
      changed=$((changed + 1))
    else
      echo "  FAIL: mlabel failed on $dev" >&2
      failed=$((failed + 1))
    fi
  fi

  echo "  now: $(blkid -s UUID -o value "$dev")"
done < <(lsblk -lnpo NAME,TYPE | awk '$2=="part"{sub("^/dev/","",$1); print $1}')

echo
echo "Duplicates found: $found changed: $changed failed/skipped: $failed"
if [[ $found -eq 0 ]]; then
  echo "OK: no duplicate XFS UUID or ESP ID on secondary disks."
fi

echo
echo "Final state:"
lsblk -f

[[ $failed -eq 0 ]] || exit 1
