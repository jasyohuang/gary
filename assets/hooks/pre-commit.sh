#!/bin/sh
# gary-hook: pre-commit module lock guard
set -eu

HOOK_DIR="$(dirname "$0")"
CHAINED="$HOOK_DIR/pre-commit.gary-chained"
if [ -x "$CHAINED" ]; then
  "$CHAINED" "$@"
fi

GARY_BIN="__GARY_BIN__"
if [ -x "$GARY_BIN" ]; then
  exec "$GARY_BIN" hook pre-commit
fi

exit 0
