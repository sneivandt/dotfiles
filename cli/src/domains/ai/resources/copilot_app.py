"""Read or conditionally update only the requested Copilot App user_settings rows."""

import hashlib
import json
from pathlib import Path
import sqlite3
import sys

path = Path(sys.argv[1]).resolve(strict=True)
desired = json.loads(sys.argv[2])
expected = sys.argv[3] if len(sys.argv) == 4 else None
mode = "ro" if expected is None else "rw"
db = sqlite3.connect(f"{path.as_uri()}?mode={mode}", uri=True, timeout=5)

with db:
    db.execute("BEGIN" if expected is None else "BEGIN IMMEDIATE")
    columns = {row[1]: row[5] for row in db.execute("PRAGMA table_info(user_settings)")}
    if columns != {"kind": 1, "name": 2, "value": 0, "revision": 0, "updated_at": 0, "deleted": 0}:
        raise ValueError("unsupported Copilot App user_settings schema")

    rows = {}
    changes = []
    for key, value in desired.items():
        row = db.execute(
            "SELECT value, revision, updated_at, deleted FROM user_settings "
            "WHERE kind = 'settings' AND name = ?",
            (key,),
        ).fetchone()
        rows[key] = row
        # JSON distinguishes true from 1 and false from 0, unlike Python equality.
        if not row or row[3] or json.dumps(json.loads(row[0])) != json.dumps(value):
            changes.append(key)

    # Keep existing values out of both the process arguments and the preview.
    stat = path.stat()
    snapshot = json.dumps([stat.st_dev, stat.st_ino, rows]).encode()
    baseline = hashlib.sha256(snapshot).hexdigest()
    if expected is not None:
        if baseline != expected:
            raise ValueError("Copilot App preferences changed during update; retry")
        db.executemany(
            """INSERT INTO user_settings (kind, name, value, revision, updated_at, deleted)
               VALUES ('settings', ?, ?, 1, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), 0)
               ON CONFLICT(kind, name) DO UPDATE SET
                 value = excluded.value, revision = user_settings.revision + 1,
                 updated_at = excluded.updated_at, deleted = 0""",
            [(key, json.dumps(desired[key])) for key in changes],
        )

print(json.dumps({"baseline": baseline, "changes": changes}))
