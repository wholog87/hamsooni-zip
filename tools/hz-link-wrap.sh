#!/usr/bin/env bash
# rustc 가 부르는 링커 자리. 실제 링커는 HZ_REAL_LINKER.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
exec python3 "$HERE/hz-link-wrap.py" "$@"
