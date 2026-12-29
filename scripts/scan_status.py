"""Read the active Linux Lap catalog without interrupting a running import."""
import json
import os
from pathlib import Path
import sqlite3
import time


def report():
    data = Path(os.getenv("XDG_DATA_HOME") or Path.home() / ".local/share") / "com.julyx10.lap"
    config = json.loads((data / "app-config.json").read_text())
    folder = Path(config.get("db_storage_dir") or data / "libraries")
    db = folder / (config["current_library_id"] + ".db")
    conn = sqlite3.connect(db.as_uri() + "?mode=ro", uri=True)
    try:
        rows = conn.execute("""
            SELECT al.id, al.path, COALESCE(al.scan_flags, 3), COUNT(a.id),
                   COUNT(CASE WHEN a.file_type = 1 AND a.width IS NOT NULL
                              AND a.height IS NOT NULL THEN 1 END),
                   COUNT(CASE WHEN a.file_type = 1 AND a.width IS NOT NULL
                              AND a.height IS NOT NULL AND a.has_faces > 0 THEN 1 END),
                   COUNT(CASE WHEN a.file_type IN (1, 3) AND a.embeds IS NOT NULL THEN 1 END)
            FROM albums al LEFT JOIN afolders f ON f.album_id = al.id
            LEFT JOIN afiles a ON a.folder_id = f.id GROUP BY al.id ORDER BY al.id
        """).fetchall()
    finally:
        conn.close()
    print(time.strftime("%H:%M:%S"), db, flush=True)
    if not rows:
        print("No albums in this catalog.", flush=True)
    for album, path, flags, files, eligible, saved, embeds in rows:
        faces = f"{saved}/{eligible}" if flags & 2 else "disabled for album"
        print(f"#{album} {path} | files {files} | face checks saved {faces} | "
              f"search embeddings saved {embeds}", flush=True)


if __name__ == "__main__":
    try:
        report()
        time.sleep(30)
        report()
    except (OSError, sqlite3.Error, ValueError, KeyError) as error:
        raise SystemExit(f"Unable to read Lap catalog: {error}")
