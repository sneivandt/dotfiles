# dotfiles APM autopilot helper (read-only).
#
# Lists which of the dotfiles-managed Copilot App workflows are already in the
# desired state (mode='autopilot', enabled=1, and an armed schedule when the
# workflow is scheduled).
#
# Invoked as: python -c <script> <db_path> <id>...
# Optional --cron-schedules <json> before the ids supplies local source metadata.
# The trailing arguments are the dotfiles-managed workflow ids; they are bound
# as query parameters in an IN (...) clause and matches are printed one id per
# line in id order, which parse_desired_ids reads back.
#
# Schema contract (version 4): the Copilot App sqlite `workflows` table must
# expose `id`, `mode`, `enabled`, `interval`, and `next_run_at`.
# `cron_expression` is additive and detected at runtime so older App schemas
# retain interval-only state checks. If the required contract changes, bump this
# version and update the Rust callers in autopilot.rs.
import json
from pathlib import Path
import sqlite3
import sys

REQUIRED_COLUMNS = frozenset({"id", "mode", "enabled", "interval", "next_run_at"})

con = sqlite3.connect(Path(sys.argv[1]).resolve().as_uri() + "?mode=ro", uri=True, timeout=5)
con.execute("PRAGMA busy_timeout=5000")
columns = {row[1] for row in con.execute("PRAGMA table_info(workflows)")}
if not columns:
    raise ValueError(
        "Copilot App workflow schema incompatibility: table 'workflows' does not exist"
    )
missing = sorted(REQUIRED_COLUMNS - columns)
if missing:
    missing_cols = ", ".join(missing)
    raise ValueError(
        "Copilot App workflow schema incompatibility: "
        f"workflows table is missing required column(s): {missing_cols}"
    )
ids = sys.argv[2:]
source_crons = {}
if ids and ids[0] == "--cron-schedules":
    source_crons = json.loads(ids[1])
    ids = ids[2:]
ph = ",".join("?" for _ in ids)
cron_column = "cron_expression" if "cron_expression" in columns else "NULL"
cron_empty = (
    "(cron_expression IS NULL OR trim(cron_expression) = '')"
    if "cron_expression" in columns
    else "1"
)
q = (
    "SELECT id, interval, " + cron_column + " FROM workflows WHERE id IN (" + ph + ") "
    "AND mode IS 'autopilot' AND enabled IS 1 "
    "AND ((interval IS 'manual' AND " + cron_empty + ") "
    "OR next_run_at > strftime('%Y-%m-%dT%H:%M:%fZ','now')) ORDER BY id"
)
for row in con.execute(q, ids):
    wid, interval, cron = row
    if wid in source_crons:
        expected = source_crons[wid]
        if (cron or "").strip() != (expected or "") or (expected and interval != "manual"):
            continue
    print(row[0])
