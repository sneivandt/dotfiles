# dotfiles APM autopilot helper.
#
# Flips the dotfiles-managed Copilot App workflows to autopilot.
#
# Invoked as: python -c <script> <db_path> <id>...
# Optional --cron-schedules <json> before the ids supplies local source metadata.
# The trailing arguments are the dotfiles-managed workflow ids. It first removes
# duplicate rows for those managed workflow definitions, then prints two
# space-separated integers -- the number of those rows present and the number it
# actually updated -- then, one per line, the id of every such row now in the
# desired state. parse_autopilot_result reads both parts back. The ids are bound
# as query parameters in an IN (...) clause so the change is scoped to exactly the
# workflows this install deployed, and the IS NOT comparisons are NULL-safe.
#
# It also removes duplicate rows for each managed workflow id and matching
# legacy unknown-owner rows for the same local package/prompt before arming the
# scheduler by setting `next_run_at` when it is unset or overdue, so the Copilot
# App shows one automation card per APM workflow and actually fires it on schedule.
# Custom cron schedules are stored as interval='manual' plus cron_expression and
# must be handled before the ordinary interval schedule.
#
# Schema contract (version 5): the Copilot App sqlite `workflows` table must
# expose `id`, `name`, `prompt`, `mode`, and `enabled`, plus the scheduling
# columns `interval`, `schedule_hour`/`schedule_minute`/`schedule_day`, and
# `next_run_at` (TEXT, ISO-8601 UTC). `cron_expression` is additive and detected
# at runtime so older App schemas retain interval-only repair. If the required
# contract changes, bump this version and update the Rust callers in autopilot.rs.
from datetime import datetime, timedelta, timezone
import json
from pathlib import Path
import sqlite3
import sys


def parse_cron_field(field, minimum, maximum, *, names=None, sunday_alias=False):
    """Expand a cron field supporting names, lists, ranges, and numeric steps."""

    def parse_value(text):
        if names and text.upper() in names:
            return names[text.upper()]
        return int(text)

    values = set()
    for item in field.split(","):
        base, separator, step_text = item.partition("/")
        step = int(step_text) if separator else 1
        if step <= 0:
            raise ValueError(f"invalid cron step: {item!r}")
        if base == "*":
            start, end = minimum, maximum
        elif "-" in base:
            start_text, end_text = base.split("-", 1)
            start, end = parse_value(start_text), parse_value(end_text)
        else:
            start = parse_value(base)
            end = maximum if separator else start
        if start < minimum or end > maximum or start > end:
            raise ValueError(f"invalid cron range: {item!r}")
        values.update(range(start, end + 1, step))
    if sunday_alias and 7 in values:
        values.remove(7)
        values.add(0)
    return values


def compute_next_cron(expression, now_local):
    """Compute the next local occurrence of a standard five-field cron."""
    fields = expression.split()
    if len(fields) != 5:
        raise ValueError(f"expected five cron fields, got {len(fields)}")
    minute_text, hour_text, month_day_text, month_text, week_day_text = fields
    minutes = parse_cron_field(minute_text, 0, 59)
    hours = parse_cron_field(hour_text, 0, 23)
    month_days = parse_cron_field(month_day_text, 1, 31)
    months = parse_cron_field(
        month_text,
        1,
        12,
        names=dict(
            zip(
                [
                    "JAN",
                    "FEB",
                    "MAR",
                    "APR",
                    "MAY",
                    "JUN",
                    "JUL",
                    "AUG",
                    "SEP",
                    "OCT",
                    "NOV",
                    "DEC",
                ],
                range(1, 13),
                strict=True,
            )
        ),
    )
    week_days = parse_cron_field(
        week_day_text,
        0,
        7,
        names=dict(zip(["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"], range(7), strict=True)),
        sunday_alias=True,
    )
    # Cron uses OR only when both day fields start with an explicit range/value.
    # A leading wildcard still restricts its expanded set when it has a step.
    wildcard_day = month_day_text.startswith("*") or week_day_text.startswith("*")

    now_utc = now_local.astimezone(timezone.utc)
    date = now_local.replace(tzinfo=None, hour=0, minute=0, second=0, microsecond=0, fold=0)
    deadline = date + timedelta(days=8 * 366)
    while date < deadline:
        if date.month not in months:
            date = (date.replace(day=28) + timedelta(days=4)).replace(day=1)
            continue
        month_day_matches = date.day in month_days
        week_day_matches = ((date.weekday() + 1) % 7) in week_days
        if wildcard_day:
            day_matches = month_day_matches and week_day_matches
        else:
            day_matches = month_day_matches or week_day_matches
        if day_matches:
            next_utc = None
            next_local = None
            # A fall-back hour has two instants per wall time. A spring-forward
            # gap has none, which the round trip detects. Compare UTC instants
            # across the whole matching day to account for both passes.
            for hour in hours:
                for minute in minutes:
                    candidate = date.replace(hour=hour, minute=minute)
                    for fold in (0, 1):
                        local_time = candidate.replace(fold=fold)
                        instant = local_time.astimezone(timezone.utc)
                        if instant <= now_utc or (next_utc is not None and instant >= next_utc):
                            continue
                        if instant.astimezone().replace(tzinfo=None) == candidate:
                            next_utc = instant
                            next_local = local_time
            if next_local is not None:
                return next_local
        date += timedelta(days=1)
    raise ValueError(f"cron has no occurrence in the next eight years: {expression!r}")


def compute_next_run(interval, cron_expression, hour, minute, day, now_local):
    """Next scheduled fire time as an ISO-8601 UTC string, or None for manual.

    schedule_hour/minute/day are interpreted in machine-local time (matching the
    Copilot App) and converted to UTC. schedule_day is 0=Sunday..6=Saturday.
    """
    if cron_expression and cron_expression.strip():
        nxt = compute_next_cron(cron_expression.strip(), now_local)
    elif interval == "hourly":
        nxt = compute_next_cron(f"{minute} * * * *", now_local)
    elif interval == "daily":
        nxt = compute_next_cron(f"{minute} {hour} * * *", now_local)
    elif interval == "weekly":
        nxt = compute_next_cron(f"{minute} {hour} * * {day}", now_local)
    else:
        return None
    return nxt.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.000Z")


def parse_utc(value):
    """Parse a stored ISO-8601 UTC next_run_at into an aware UTC datetime, or None."""
    if not isinstance(value, str):
        return None
    text = value.strip()
    if not text:
        return None
    if text.endswith("Z"):
        text = text[:-1] + "+00:00"
    try:
        parsed = datetime.fromisoformat(text)
    except ValueError:
        return None
    if parsed.tzinfo is None:
        return None
    return parsed.astimezone(timezone.utc)


def table_has_rowid(connection):
    """Whether the workflows table exposes SQLite's implicit rowid."""
    try:
        connection.execute("SELECT rowid FROM workflows LIMIT 0")
    except sqlite3.OperationalError as exc:
        if "no such column: rowid" in str(exc):
            return False
        raise
    return True


def dedupe_exact_workflow_ids(connection, workflow_ids, placeholders):
    """Collapse exact id duplicates from repeated APM installs."""
    if not table_has_rowid(connection):
        return

    connection.execute(
        "DELETE FROM workflows "
        "WHERE id IN (" + placeholders + ") "
        "AND rowid NOT IN ("
        "SELECT MAX(rowid) FROM workflows WHERE id IN (" + placeholders + ") GROUP BY id"
        ")",
        workflow_ids + workflow_ids,
    )


def workflow_definition_columns(columns):
    definition_columns = [
        "name",
        "prompt",
        "interval",
        "schedule_hour",
        "schedule_minute",
        "schedule_day",
    ]
    if "cron_expression" in columns:
        definition_columns.append("cron_expression")
    return definition_columns


def snapshot_local_definitions(connection, workflow_ids, definition_columns):
    selected = ", ".join(definition_columns)
    snapshots = {}
    for workflow_id in workflow_ids:
        prefix = "apm--_local--"
        if not workflow_id.startswith(prefix):
            continue
        suffix = workflow_id[len(prefix) :]
        if "--" not in suffix:
            continue
        definition = connection.execute(
            "SELECT " + selected + " FROM workflows WHERE id=?", (workflow_id,)
        ).fetchone()
        if definition is not None:
            snapshots[workflow_id] = definition
    return snapshots


def dedupe_legacy_unknown_workflows(connection, workflow_ids, definition_columns, pre_definitions):
    """Remove migrated apm--unknown--* rows matching current apm--_local--* definitions."""
    # Only the old owner spelling of the same local package/prompt establishes
    # a migration relationship. Equal visible definitions do not prove ownership.
    selected = ", ".join(definition_columns)
    matches = " AND ".join(column + " IS ?" for column in definition_columns)
    for workflow_id in workflow_ids:
        prefix = "apm--_local--"
        if not workflow_id.startswith(prefix):
            continue
        suffix = workflow_id[len(prefix) :]
        if "--" not in suffix:
            continue
        legacy_id = "apm--unknown--" + suffix
        if legacy_id in workflow_ids:
            continue
        candidates = []
        post_definition = connection.execute(
            "SELECT " + selected + " FROM workflows WHERE id=?", (workflow_id,)
        ).fetchone()
        if post_definition is not None:
            candidates.append(post_definition)
        pre_definition = pre_definitions.get(workflow_id)
        if pre_definition is not None and pre_definition not in candidates:
            candidates.append(pre_definition)
        for definition in candidates:
            connection.execute(
                "DELETE FROM workflows WHERE id=? AND " + matches,
                (legacy_id, *definition),
            )


REQUIRED_COLUMNS = frozenset(
    {
        "id",
        "name",
        "prompt",
        "mode",
        "enabled",
        "interval",
        "schedule_hour",
        "schedule_minute",
        "schedule_day",
        "next_run_at",
    }
)


def validate_workflows_schema(connection):
    """Verify the Copilot App workflows table matches the expected schema contract."""
    columns = {row[1] for row in connection.execute("PRAGMA table_info(workflows)")}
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
    return columns


con = sqlite3.connect(Path(sys.argv[1]).resolve().as_uri() + "?mode=rw", uri=True, timeout=5)
con.execute("PRAGMA busy_timeout=5000")
columns = validate_workflows_schema(con)
ids = sys.argv[2:]
source_crons = {}
if ids and ids[0] == "--cron-schedules":
    source_crons = json.loads(ids[1])
    ids = ids[2:]
ph = ",".join("?" for _ in ids)
# Source metadata can include stale lock entries; only live rows need repair.
ids = [
    row[0]
    for row in con.execute(
        "SELECT DISTINCT id FROM workflows WHERE id IN (" + ph + ") ORDER BY id", ids
    )
]
ph = ",".join("?" for _ in ids)
if "cron_expression" not in columns and any(source_crons.get(wid) for wid in ids):
    raise ValueError("the workflows table has no cron_expression column; update the Copilot App")
matched = con.execute("SELECT COUNT(*) FROM workflows WHERE id IN (" + ph + ")", ids).fetchone()[0]
dedupe_exact_workflow_ids(con, ids, ph)
definition_columns = workflow_definition_columns(columns)
pre_definitions = snapshot_local_definitions(con, ids, definition_columns)
if "cron_expression" in columns:
    for wid in ids:
        if wid not in source_crons:
            continue
        cron = source_crons[wid]
        # APM 0.33 ignores source cron metadata. Restore it before arming, and
        # invalidate the old fire time when the source schedule changes.
        con.execute(
            "UPDATE workflows SET cron_expression=?, "
            "interval=CASE WHEN ? IS NOT NULL THEN 'manual' ELSE interval END, "
            "next_run_at=NULL WHERE id=? AND "
            "(NULLIF(trim(cron_expression), '') IS NOT ? "
            "OR (? IS NOT NULL AND interval IS NOT 'manual'))",
            (cron, cron, wid, cron, cron),
        )
dedupe_legacy_unknown_workflows(con, ids, definition_columns, pre_definitions)
cur = con.execute(
    "UPDATE workflows SET mode='autopilot', enabled=1 WHERE id IN ("
    + ph
    + ") AND (mode IS NOT 'autopilot' OR enabled IS NOT 1)",
    ids,
)
# Arm the scheduler: set next_run_at on managed rows that are unarmed (NULL) or
# overdue (<= now), so the app fires them on schedule. A valid future next_run_at
# is left untouched to avoid rescheduling on every install; manual rows without a
# custom cron expression are skipped.
# Keep local wall time naive: astimezone() on each future candidate must resolve
# that date's local offset, not retain today's fixed UTC offset across DST.
now_local = datetime.now()
now_utc = now_local.astimezone(timezone.utc)
cron_column = "cron_expression" if "cron_expression" in columns else "NULL"
sched = con.execute(
    "SELECT id, interval, " + cron_column + ", schedule_hour, schedule_minute, "
    "schedule_day, next_run_at FROM workflows WHERE id IN (" + ph + ")",
    ids,
).fetchall()
for wid, interval, cron_expression, hour, minute, day, nra in sched:
    target = compute_next_run(
        interval,
        cron_expression,
        9 if hour is None else hour,
        0 if minute is None else minute,
        1 if day is None else day,
        now_local,
    )
    if target is None:
        continue
    existing = parse_utc(nra)
    if existing is None or existing <= now_utc:
        con.execute("UPDATE workflows SET next_run_at=? WHERE id=?", (target, wid))
con.commit()
print(matched, cur.rowcount)
cron_empty = (
    "(cron_expression IS NULL OR trim(cron_expression) = '')"
    if "cron_expression" in columns
    else "1"
)
desired = (
    "SELECT id FROM workflows WHERE id IN (" + ph + ") "
    "AND mode IS 'autopilot' AND enabled IS 1 "
    "AND ((interval IS 'manual' AND " + cron_empty + ") "
    "OR next_run_at > strftime('%Y-%m-%dT%H:%M:%fZ','now')) ORDER BY id"
)
for row in con.execute(desired, ids):
    print(row[0])
