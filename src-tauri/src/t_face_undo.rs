use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex};

const MAX_UNDO_HISTORY: usize = 30;

#[derive(Debug, Clone)]
pub struct PersonRow {
    pub id: i64,
    pub name: Option<String>,
    pub cover_face_id: Option<i64>,
    pub thumbnail: Option<Vec<u8>>,
    pub created_at: Option<i64>,
    pub kind: String,
}

#[derive(Debug, Clone)]
pub struct FacePatchRow {
    pub id: i64,
    pub person_id: Option<i64>,
    pub confirmed: i64,
    pub kind: String,
    pub species: Option<String>,
    /// Present only when the mutation may have changed the embedding (e.g. person <-> pet).
    pub embedding: Option<Option<Vec<u8>>>,
}

#[derive(Debug, Clone)]
pub struct FaceFullRow {
    pub id: i64,
    pub file_id: i64,
    pub bbox: Option<String>,
    pub embedding: Option<Vec<u8>>,
    pub person_id: Option<i64>,
    pub created_at: Option<i64>,
    pub confirmed: i64,
    pub low_quality: i64,
    pub kind: String,
    pub species: Option<String>,
    pub video_ts: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct FaceUndoRecord {
    pub id: u64,
    pub db_path: String,
    pub restore_persons: Vec<PersonRow>,
    pub delete_person_ids: Vec<i64>,
    pub restore_face_patches: Vec<FacePatchRow>,
    pub restore_deleted_faces: Vec<FaceFullRow>,
    pub delete_face_ids: Vec<i64>,
    pub restore_rejections: Vec<(i64, i64)>,
    pub delete_rejections: Vec<(i64, i64)>,
    pub delete_dismissal_ids: Vec<i64>,
    pub restore_file_has_faces: Vec<(i64, Option<i64>)>,
    pub affected_person_ids: Vec<i64>,
    pub affected_file_ids: Vec<i64>,
}

#[derive(Debug, Serialize, Clone)]
pub struct UndoFaceActionResult {
    pub undo_id: u64,
    pub affected_person_ids: Vec<i64>,
    pub affected_file_ids: Vec<i64>,
    pub remaining_count: usize,
}

#[derive(Default)]
struct FaceUndoStack {
    next_id: u64,
    records: Vec<FaceUndoRecord>,
}

#[derive(Clone, Default)]
pub struct FaceUndoState(Arc<Mutex<FaceUndoStack>>);

impl FaceUndoState {
    pub fn push(&self, mut record: FaceUndoRecord) -> u64 {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.next_id = guard.next_id.saturating_add(1);
        let id = guard.next_id;
        record.id = id;
        // Drop entries belonging to a different library DB.
        if !record.db_path.is_empty() {
            guard.records.retain(|r| r.db_path == record.db_path);
        }
        guard.records.push(record);
        if guard.records.len() > MAX_UNDO_HISTORY {
            let excess = guard.records.len() - MAX_UNDO_HISTORY;
            guard.records.drain(0..excess);
        }
        id
    }

    pub fn clear(&self) {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.records.clear();
    }

    pub fn count(&self, current_db_path: &str) -> usize {
        let guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .records
            .iter()
            .filter(|r| r.db_path == current_db_path)
            .count()
    }

    /// Pop and apply the latest undo entry (or specifically `undo_id` if it is on top of the stack).
    pub fn undo_with_conn(
        &self,
        conn: &mut Connection,
        current_db_path: &str,
        expected_undo_id: Option<u64>,
    ) -> Result<Option<UndoFaceActionResult>, String> {
        let (record, remaining) = {
            let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
            guard.records.retain(|r| r.db_path == current_db_path);
            let Some(last) = guard.records.last() else {
                return Ok(None);
            };
            if let Some(expected) = expected_undo_id {
                if last.id != expected {
                    return Ok(None);
                }
            }
            let record = guard.records.pop().expect("non-empty stack");
            let remaining = guard.records.len();
            (record, remaining)
        };

        if let Err(err) = apply_undo_record(conn, &record) {
            // Restore the record onto the stack if the transaction failed.
            let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
            guard.records.push(record);
            return Err(err);
        }

        Ok(Some(UndoFaceActionResult {
            undo_id: record.id,
            affected_person_ids: record.affected_person_ids,
            affected_file_ids: record.affected_file_ids,
            remaining_count: remaining,
        }))
    }
}

/// Collects exact row-level before-state for a single face/person mutation.
#[derive(Default)]
pub struct FaceUndoCapture {
    restore_persons: BTreeMap<i64, PersonRow>,
    delete_person_ids: BTreeSet<i64>,
    restore_face_patches: BTreeMap<i64, FacePatchRow>,
    restore_deleted_faces: BTreeMap<i64, FaceFullRow>,
    delete_face_ids: BTreeSet<i64>,
    pre_rejections: HashSet<(i64, i64)>,
    delete_rejections: BTreeSet<(i64, i64)>,
    delete_dismissal_ids: BTreeSet<i64>,
    restore_file_has_faces: HashMap<i64, Option<i64>>,
    affected_person_ids: BTreeSet<i64>,
    affected_file_ids: BTreeSet<i64>,
}

impl FaceUndoCapture {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.restore_persons.is_empty()
            && self.delete_person_ids.is_empty()
            && self.restore_face_patches.is_empty()
            && self.restore_deleted_faces.is_empty()
            && self.delete_face_ids.is_empty()
            && self.pre_rejections.is_empty()
            && self.delete_rejections.is_empty()
            && self.delete_dismissal_ids.is_empty()
            && self.restore_file_has_faces.is_empty()
    }

    pub fn snapshot_person(&mut self, conn: &Connection, person_id: i64) -> Result<(), String> {
        self.affected_person_ids.insert(person_id);
        if self.restore_persons.contains_key(&person_id) {
            return Ok(());
        }
        let row: Option<PersonRow> = conn
            .query_row(
                "SELECT id, name, cover_face_id, thumbnail, created_at, COALESCE(kind, 'person')
                 FROM persons WHERE id = ?1",
                params![person_id],
                |r| {
                    Ok(PersonRow {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        cover_face_id: r.get(2)?,
                        thumbnail: r.get(3)?,
                        created_at: r.get(4)?,
                        kind: r.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some(person) = row {
            self.restore_persons.insert(person_id, person);
        }
        Ok(())
    }

    pub fn snapshot_person_faces(&mut self, conn: &Connection, person_id: i64) -> Result<(), String> {
        self.affected_person_ids.insert(person_id);
        let mut stmt = conn
            .prepare(
                "SELECT id, file_id, person_id, confirmed, COALESCE(kind, 'face'), species
                 FROM faces WHERE person_id = ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![person_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<String>>(5)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (id, file_id, pid, confirmed, kind, species) = row.map_err(|e| e.to_string())?;
            self.affected_file_ids.insert(file_id);
            self.restore_face_patches.entry(id).or_insert(FacePatchRow {
                id,
                person_id: pid,
                confirmed,
                kind,
                species,
                embedding: None,
            });
        }
        Ok(())
    }

    pub fn snapshot_face_patch(
        &mut self,
        conn: &Connection,
        face_id: i64,
        include_embedding: bool,
    ) -> Result<(), String> {
        if let Some(existing) = self.restore_face_patches.get_mut(&face_id) {
            if include_embedding && existing.embedding.is_none() {
                let emb: Option<Option<Vec<u8>>> = conn
                    .query_row(
                        "SELECT embedding FROM faces WHERE id = ?1",
                        params![face_id],
                        |r| r.get::<_, Option<Vec<u8>>>(0),
                    )
                    .optional()
                    .map_err(|e| e.to_string())?;
                if let Some(emb) = emb {
                    existing.embedding = Some(emb);
                }
            }
            return Ok(());
        }
        let row: Option<(i64, i64, Option<i64>, i64, String, Option<String>, Option<Vec<u8>>)> = conn
            .query_row(
                "SELECT id, file_id, person_id, confirmed, COALESCE(kind, 'face'), species,
                        CASE WHEN ?2 THEN embedding ELSE NULL END
                 FROM faces WHERE id = ?1",
                params![face_id, include_embedding as i64],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some((id, file_id, person_id, confirmed, kind, species, emb)) = row {
            self.affected_file_ids.insert(file_id);
            if let Some(pid) = person_id {
                self.affected_person_ids.insert(pid);
            }
            self.restore_face_patches.insert(
                id,
                FacePatchRow {
                    id,
                    person_id,
                    confirmed,
                    kind,
                    species,
                    embedding: if include_embedding { Some(emb) } else { None },
                },
            );
        }
        Ok(())
    }

    pub fn snapshot_face_full(&mut self, conn: &Connection, face_id: i64) -> Result<(), String> {
        if self.restore_deleted_faces.contains_key(&face_id) {
            return Ok(());
        }
        let row: Option<FaceFullRow> = conn
            .query_row(
                "SELECT id, file_id, bbox, embedding, person_id, created_at, confirmed,
                        low_quality, COALESCE(kind, 'face'), species, video_ts
                 FROM faces WHERE id = ?1",
                params![face_id],
                |r| {
                    Ok(FaceFullRow {
                        id: r.get(0)?,
                        file_id: r.get(1)?,
                        bbox: r.get(2)?,
                        embedding: r.get(3)?,
                        person_id: r.get(4)?,
                        created_at: r.get(5)?,
                        confirmed: r.get(6)?,
                        low_quality: r.get(7)?,
                        kind: r.get(8)?,
                        species: r.get(9)?,
                        video_ts: r.get(10)?,
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some(face) = row {
            self.affected_file_ids.insert(face.file_id);
            if let Some(pid) = face.person_id {
                self.affected_person_ids.insert(pid);
            }
            self.restore_deleted_faces.insert(face_id, face);
        }
        Ok(())
    }

    pub fn snapshot_file_faces_for_person(
        &mut self,
        conn: &Connection,
        file_id: i64,
        person_id: i64,
        full: bool,
    ) -> Result<(), String> {
        let mut stmt = conn
            .prepare("SELECT id FROM faces WHERE file_id = ?1 AND person_id = ?2")
            .map_err(|e| e.to_string())?;
        let ids: Vec<i64> = stmt
            .query_map(params![file_id, person_id], |r| r.get(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        for id in ids {
            if full {
                self.snapshot_face_full(conn, id)?;
            } else {
                self.snapshot_face_patch(conn, id, false)?;
            }
        }
        Ok(())
    }

    pub fn snapshot_file_has_faces(&mut self, conn: &Connection, file_id: i64) -> Result<(), String> {
        self.affected_file_ids.insert(file_id);
        if self.restore_file_has_faces.contains_key(&file_id) {
            return Ok(());
        }
        let val: Option<Option<i64>> = conn
            .query_row(
                "SELECT has_faces FROM afiles WHERE id = ?1",
                params![file_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some(has_faces) = val {
            self.restore_file_has_faces.insert(file_id, has_faces);
        }
        Ok(())
    }

    pub fn snapshot_rejections_for_person(
        &mut self,
        conn: &Connection,
        person_id: i64,
    ) -> Result<(), String> {
        let mut stmt = conn
            .prepare("SELECT face_id, person_id FROM face_rejections WHERE person_id = ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![person_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
            .map_err(|e| e.to_string())?;
        for row in rows {
            self.pre_rejections.insert(row.map_err(|e| e.to_string())?);
        }
        Ok(())
    }

    pub fn snapshot_rejections_for_face(
        &mut self,
        conn: &Connection,
        face_id: i64,
    ) -> Result<(), String> {
        let mut stmt = conn
            .prepare("SELECT face_id, person_id FROM face_rejections WHERE face_id = ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![face_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
            .map_err(|e| e.to_string())?;
        for row in rows {
            self.pre_rejections.insert(row.map_err(|e| e.to_string())?);
        }
        Ok(())
    }

    pub fn record_created_person(&mut self, person_id: i64) {
        self.affected_person_ids.insert(person_id);
        self.delete_person_ids.insert(person_id);
    }

    pub fn record_created_face(&mut self, face_id: i64) {
        self.delete_face_ids.insert(face_id);
    }

    pub fn record_created_dismissal(&mut self, dismissal_id: i64) {
        self.delete_dismissal_ids.insert(dismissal_id);
    }

    pub fn record_added_rejection(&mut self, face_id: i64, person_id: i64) {
        if !self.pre_rejections.contains(&(face_id, person_id)) {
            self.delete_rejections.insert((face_id, person_id));
        }
    }

    pub fn capture_new_rejections_for_person(
        &mut self,
        conn: &Connection,
        person_id: i64,
    ) -> Result<(), String> {
        let mut stmt = conn
            .prepare("SELECT face_id, person_id FROM face_rejections WHERE person_id = ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![person_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
            .map_err(|e| e.to_string())?;
        for row in rows {
            let pair = row.map_err(|e| e.to_string())?;
            if !self.pre_rejections.contains(&pair) {
                self.delete_rejections.insert(pair);
            }
        }
        Ok(())
    }

    pub fn finish(self, db_path: String) -> FaceUndoRecord {
        FaceUndoRecord {
            id: 0,
            db_path,
            restore_persons: self.restore_persons.into_values().collect(),
            delete_person_ids: self.delete_person_ids.into_iter().collect(),
            restore_face_patches: self.restore_face_patches.into_values().collect(),
            restore_deleted_faces: self.restore_deleted_faces.into_values().collect(),
            delete_face_ids: self.delete_face_ids.into_iter().collect(),
            restore_rejections: self.pre_rejections.into_iter().collect(),
            delete_rejections: self.delete_rejections.into_iter().collect(),
            delete_dismissal_ids: self.delete_dismissal_ids.into_iter().collect(),
            restore_file_has_faces: self.restore_file_has_faces.into_iter().collect(),
            affected_person_ids: self.affected_person_ids.into_iter().collect(),
            affected_file_ids: self.affected_file_ids.into_iter().collect(),
        }
    }
}

pub fn apply_undo_record(conn: &mut Connection, record: &FaceUndoRecord) -> Result<(), String> {
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;

    // 1. Upsert original persons FIRST (without triggering ON DELETE cascades) so restored faces
    //    can safely reference their original person_id under PRAGMA foreign_keys = ON.
    for person in &record.restore_persons {
        tx.execute(
            "INSERT INTO persons (id, name, cover_face_id, thumbnail, created_at, kind)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               cover_face_id = excluded.cover_face_id,
               thumbnail = excluded.thumbnail,
               created_at = excluded.created_at,
               kind = excluded.kind",
            params![
                person.id,
                person.name,
                person.cover_face_id,
                person.thumbnail,
                person.created_at,
                person.kind
            ],
        )
        .map_err(|e| e.to_string())?;
    }

    // 2. Delete newly created faces (e.g. manual tags added by the undone action).
    for &face_id in &record.delete_face_ids {
        tx.execute("DELETE FROM face_rejections WHERE face_id = ?1", params![face_id])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM faces WHERE id = ?1", params![face_id])
            .map_err(|e| e.to_string())?;
    }

    // 3. Re-insert deleted faces (only if their file still exists in afiles).
    for face in &record.restore_deleted_faces {
        let file_exists: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM afiles WHERE id = ?1)",
                params![face.file_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !file_exists {
            continue;
        }
        tx.execute(
            "INSERT INTO faces (id, file_id, bbox, embedding, person_id, created_at, confirmed, low_quality, kind, species, video_ts)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
               file_id = excluded.file_id,
               bbox = excluded.bbox,
               embedding = excluded.embedding,
               person_id = excluded.person_id,
               created_at = excluded.created_at,
               confirmed = excluded.confirmed,
               low_quality = excluded.low_quality,
               kind = excluded.kind,
               species = excluded.species,
               video_ts = excluded.video_ts",
            params![
                face.id,
                face.file_id,
                face.bbox,
                face.embedding,
                face.person_id,
                face.created_at,
                face.confirmed,
                face.low_quality,
                face.kind,
                face.species,
                face.video_ts,
            ],
        )
        .map_err(|e| e.to_string())?;
    }

    // 4. Patch modified faces back to their previous person/confirmed/kind/species/embedding.
    for patch in &record.restore_face_patches {
        if let Some(emb) = &patch.embedding {
            tx.execute(
                "UPDATE faces SET person_id = ?1, confirmed = ?2, kind = ?3, species = ?4, embedding = ?5
                 WHERE id = ?6",
                params![patch.person_id, patch.confirmed, patch.kind, patch.species, emb, patch.id],
            )
            .map_err(|e| e.to_string())?;
        } else {
            tx.execute(
                "UPDATE faces SET person_id = ?1, confirmed = ?2, kind = ?3, species = ?4
                 WHERE id = ?5",
                params![patch.person_id, patch.confirmed, patch.kind, patch.species, patch.id],
            )
            .map_err(|e| e.to_string())?;
        }
    }

    // 5. Remove rejections inserted by the undone action.
    for &(face_id, person_id) in &record.delete_rejections {
        tx.execute(
            "DELETE FROM face_rejections WHERE face_id = ?1 AND person_id = ?2",
            params![face_id, person_id],
        )
        .map_err(|e| e.to_string())?;
    }

    // 6. Re-insert rejections that existed before the undone action (when both rows exist).
    for &(face_id, person_id) in &record.restore_rejections {
        tx.execute(
            "INSERT OR IGNORE INTO face_rejections (face_id, person_id)
             SELECT ?1, ?2
             WHERE EXISTS(SELECT 1 FROM faces WHERE id = ?1)
               AND EXISTS(SELECT 1 FROM persons WHERE id = ?2)",
            params![face_id, person_id],
        )
        .map_err(|e| e.to_string())?;
    }

    // 7. Delete dismissals inserted by the undone action.
    for &dismissal_id in &record.delete_dismissal_ids {
        tx.execute("DELETE FROM face_dismissals WHERE id = ?1", params![dismissal_id])
            .map_err(|e| e.to_string())?;
    }

    // 8. Restore afiles.has_faces where changed.
    for &(file_id, has_faces) in &record.restore_file_has_faces {
        tx.execute(
            "UPDATE afiles SET has_faces = ?1 WHERE id = ?2",
            params![has_faces, file_id],
        )
        .map_err(|e| e.to_string())?;
    }

    // 9. Delete persons that were newly created by the undone action (only if now empty).
    for &person_id in &record.delete_person_ids {
        tx.execute(
            "DELETE FROM persons WHERE id = ?1
               AND NOT EXISTS (SELECT 1 FROM faces WHERE person_id = ?1)",
            params![person_id],
        )
        .map_err(|e| e.to_string())?;
    }

    tx.commit().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::t_sqlite::{Face, Person};

    fn setup_face_test_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE afiles (
                id INTEGER PRIMARY KEY,
                folder_id INTEGER NOT NULL DEFAULT 1,
                name TEXT NOT NULL DEFAULT 'photo.jpg',
                file_type INTEGER DEFAULT 1,
                width INTEGER DEFAULT 1000,
                height INTEGER DEFAULT 1000,
                live_photo_video_id INTEGER,
                has_faces INTEGER DEFAULT 1
             );
             CREATE TABLE afolders (
                id INTEGER PRIMARY KEY,
                path TEXT NOT NULL DEFAULT '/photos',
                album_id INTEGER NOT NULL DEFAULT 1,
                is_excluded_from_search INTEGER DEFAULT 0
             );
             CREATE TABLE albums (
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL DEFAULT 'Album',
                path TEXT NOT NULL DEFAULT '/photos',
                file_types INTEGER DEFAULT 7,
                small_image_filter INTEGER DEFAULT 0,
                excluded_folders TEXT DEFAULT '[]',
                is_hidden INTEGER DEFAULT 0
             );
             CREATE TABLE persons (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT,
                cover_face_id INTEGER,
                thumbnail BLOB,
                created_at INTEGER,
                kind TEXT NOT NULL DEFAULT 'person'
             );
             CREATE TABLE faces (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                file_id INTEGER NOT NULL,
                bbox TEXT,
                embedding BLOB,
                person_id INTEGER,
                created_at INTEGER,
                confirmed INTEGER NOT NULL DEFAULT 0,
                low_quality INTEGER NOT NULL DEFAULT 0,
                kind TEXT NOT NULL DEFAULT 'face',
                species TEXT,
                video_ts INTEGER,
                FOREIGN KEY (file_id) REFERENCES afiles(id) ON DELETE CASCADE,
                FOREIGN KEY (person_id) REFERENCES persons(id) ON DELETE SET NULL
             );
             CREATE TABLE face_rejections (
                face_id INTEGER NOT NULL,
                person_id INTEGER NOT NULL,
                PRIMARY KEY (face_id, person_id),
                FOREIGN KEY (face_id) REFERENCES faces(id) ON DELETE CASCADE,
                FOREIGN KEY (person_id) REFERENCES persons(id) ON DELETE CASCADE
             );
             CREATE TABLE face_dismissals (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                file_id INTEGER NOT NULL,
                kind TEXT NOT NULL DEFAULT 'face',
                bbox TEXT NOT NULL,
                created_at INTEGER,
                FOREIGN KEY (file_id) REFERENCES afiles(id) ON DELETE CASCADE
             );
             INSERT INTO albums (id, name) VALUES (1, 'Main');
             INSERT INTO afolders (id, path, album_id) VALUES (1, '/photos', 1);",
        )
        .unwrap();
        conn
    }

    fn unit_emb(axis: usize) -> Vec<u8> {
        let mut v = vec![0.0f32; 8];
        v[axis] = 1.0;
        v.iter().flat_map(|f| f.to_le_bytes()).collect()
    }

    #[test]
    fn undo_whole_group_merge_and_expand_restores_200_faces_and_original_person() {
        let mut conn = setup_face_test_db();
        let undo_state = FaceUndoState::default();

        // Person 1: existing named person ("Wrong Person") with 5 faces
        conn.execute(
            "INSERT INTO persons (id, name, thumbnail, created_at, kind) VALUES (1, 'Wrong Person', X'AABB', 100, 'person')",
            [],
        ).unwrap();
        // Person 2: auto-group ("Person 54") with 200 faces
        conn.execute(
            "INSERT INTO persons (id, name, thumbnail, created_at, kind) VALUES (2, 'Person 54', X'CCDD', 200, 'person')",
            [],
        ).unwrap();
        // Person 3: another small auto-group that expand_from_seeds will pull in!
        conn.execute(
            "INSERT INTO persons (id, name, thumbnail, created_at, kind) VALUES (3, 'Person 99', X'EEFF', 300, 'person')",
            [],
        ).unwrap();

        let emb_group = unit_emb(0);
        let emb_wrong = unit_emb(1);

        // 5 files for Wrong Person
        for i in 1..=5i64 {
            conn.execute("INSERT INTO afiles (id, name) VALUES (?1, 'w.jpg')", params![i]).unwrap();
            conn.execute(
                "INSERT INTO faces (id, file_id, bbox, embedding, person_id, confirmed, kind) VALUES (?1, ?1, '{\"x\":1,\"y\":1,\"width\":10,\"height\":10}', ?2, 1, 0, 'face')",
                params![i, emb_wrong],
            ).unwrap();
        }
        // 200 files for Person 54
        for i in 10..210i64 {
            conn.execute("INSERT INTO afiles (id, name) VALUES (?1, 'p.jpg')", params![i]).unwrap();
            conn.execute(
                "INSERT INTO faces (id, file_id, bbox, embedding, person_id, confirmed, kind) VALUES (?1, ?1, '{\"x\":1,\"y\":1,\"width\":10,\"height\":10}', ?2, 2, 0, 'face')",
                params![i, emb_group],
            ).unwrap();
        }
        // 2 extra files in Person 99 with identical embedding (so expand_from_seeds absorbs them and deletes Person 99!)
        for i in 300..302i64 {
            conn.execute("INSERT INTO afiles (id, name) VALUES (?1, 'e.jpg')", params![i]).unwrap();
            conn.execute(
                "INSERT INTO faces (id, file_id, bbox, embedding, person_id, confirmed, kind) VALUES (?1, ?1, '{\"x\":1,\"y\":1,\"width\":10,\"height\":10}', ?2, 3, 0, 'face')",
                params![i, emb_group],
            ).unwrap();
        }

        // Capture before whole-group merge + expand
        let mut capture = FaceUndoCapture::new();
        capture.snapshot_person(&conn, 1).unwrap();
        capture.snapshot_person_faces(&conn, 1).unwrap();
        capture.snapshot_rejections_for_person(&conn, 1).unwrap();
        capture.snapshot_person(&conn, 2).unwrap();
        capture.snapshot_person_faces(&conn, 2).unwrap();
        capture.snapshot_rejections_for_person(&conn, 2).unwrap();

        let seeds = Face::ids_of_person(&conn, 2).unwrap();
        Person::merge_with_conn(&mut conn, &[2], 1, None).unwrap();
        capture.capture_new_rejections_for_person(&conn, 1).unwrap();
        let added = Face::expand_from_seeds_with_undo(&conn, 1, &seeds, Some(&mut capture)).unwrap();
        assert_eq!(added, 2);

        let undo_id = undo_state.push(capture.finish("test.db".into()));

        // Verify post-merge state: all 207 faces belong to Person 1; Person 2 and 3 are deleted!
        let p1_count: i64 = conn.query_row("SELECT COUNT(*) FROM faces WHERE person_id = 1", [], |r| r.get(0)).unwrap();
        assert_eq!(p1_count, 207);
        let p2_exists: i64 = conn.query_row("SELECT COUNT(*) FROM persons WHERE id IN (2, 3)", [], |r| r.get(0)).unwrap();
        assert_eq!(p2_exists, 0);

        // Undo!
        let undone = undo_state.undo_with_conn(&mut conn, "test.db", Some(undo_id)).unwrap().unwrap();
        assert_eq!(undone.undo_id, undo_id);
        assert_eq!(undone.remaining_count, 0);

        // Every single face & person must be restored identically!
        let p1_count_after: i64 = conn.query_row("SELECT COUNT(*) FROM faces WHERE person_id = 1 AND confirmed = 0", [], |r| r.get(0)).unwrap();
        let p2_count_after: i64 = conn.query_row("SELECT COUNT(*) FROM faces WHERE person_id = 2 AND confirmed = 0", [], |r| r.get(0)).unwrap();
        let p3_count_after: i64 = conn.query_row("SELECT COUNT(*) FROM faces WHERE person_id = 3 AND confirmed = 0", [], |r| r.get(0)).unwrap();
        assert_eq!(p1_count_after, 5);
        assert_eq!(p2_count_after, 200);
        assert_eq!(p3_count_after, 2);

        let (p2_name, p2_thumb): (Option<String>, Option<Vec<u8>>) = conn
            .query_row("SELECT name, thumbnail FROM persons WHERE id = 2", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(p2_name.as_deref(), Some("Person 54"));
        assert_eq!(p2_thumb.as_deref(), Some(&[0xCC, 0xDD][..]));

        let (p3_name, p3_thumb): (Option<String>, Option<Vec<u8>>) = conn
            .query_row("SELECT name, thumbnail FROM persons WHERE id = 3", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(p3_name.as_deref(), Some("Person 99"));
        assert_eq!(p3_thumb.as_deref(), Some(&[0xEE, 0xFF][..]));
    }

    #[test]
    fn undo_delete_face_restores_face_person_and_removes_dismissal() {
        let mut conn = setup_face_test_db();
        let undo_state = FaceUndoState::default();

        conn.execute("INSERT INTO afiles (id, name, has_faces) VALUES (1, 'a.jpg', 1)", []).unwrap();
        conn.execute("INSERT INTO persons (id, name, kind) VALUES (10, 'Dad', 'person')", []).unwrap();
        conn.execute(
            "INSERT INTO faces (id, file_id, bbox, person_id, confirmed, kind) VALUES (100, 1, '{\"x\":10,\"y\":20,\"width\":30,\"height\":40}', 10, 1, 'face')",
            [],
        ).unwrap();

        let mut capture = FaceUndoCapture::new();
        capture.snapshot_face_full(&conn, 100).unwrap();
        capture.snapshot_person(&conn, 10).unwrap();
        capture.snapshot_rejections_for_face(&conn, 100).unwrap();
        capture.snapshot_file_has_faces(&conn, 1).unwrap();

        let (old_person, dismissal_id) = Face::delete_face_with_conn_and_dismissal(&mut conn, 100).unwrap();
        assert_eq!(old_person, Some(10));
        if let Some(did) = dismissal_id {
            capture.record_created_dismissal(did);
        }
        let undo_id = undo_state.push(capture.finish("test.db".into()));

        // Verify deleted & dismissal recorded & person deleted & has_faces=2
        let face_count: i64 = conn.query_row("SELECT COUNT(*) FROM faces", [], |r| r.get(0)).unwrap();
        let dismissal_count: i64 = conn.query_row("SELECT COUNT(*) FROM face_dismissals", [], |r| r.get(0)).unwrap();
        let has_faces: i64 = conn.query_row("SELECT has_faces FROM afiles WHERE id = 1", [], |r| r.get(0)).unwrap();
        assert_eq!(face_count, 0);
        assert_eq!(dismissal_count, 1);
        assert_eq!(has_faces, 2);

        // Undo!
        undo_state.undo_with_conn(&mut conn, "test.db", Some(undo_id)).unwrap().unwrap();
        let face_person: Option<i64> = conn.query_row("SELECT person_id FROM faces WHERE id = 100", [], |r| r.get(0)).unwrap();
        let dismissal_after: i64 = conn.query_row("SELECT COUNT(*) FROM face_dismissals", [], |r| r.get(0)).unwrap();
        let has_faces_after: i64 = conn.query_row("SELECT has_faces FROM afiles WHERE id = 1", [], |r| r.get(0)).unwrap();
        assert_eq!(face_person, Some(10));
        assert_eq!(dismissal_after, 0);
        assert_eq!(has_faces_after, 1);
    }

    #[test]
    fn undo_stack_handles_lifo_rename_and_new_person_assignment() {
        let mut conn = setup_face_test_db();
        let undo_state = FaceUndoState::default();

        conn.execute("INSERT INTO afiles (id, name) VALUES (1, 'a.jpg')", []).unwrap();
        conn.execute("INSERT INTO persons (id, name, kind) VALUES (10, 'Person 1', 'person')", []).unwrap();
        conn.execute(
            "INSERT INTO faces (id, file_id, bbox, person_id, confirmed, kind) VALUES (100, 1, '{\"x\":1,\"y\":1,\"width\":10,\"height\":10}', 10, 0, 'face')",
            [],
        ).unwrap();

        // Action 1: rename Person 1 -> Dad
        let mut cap1 = FaceUndoCapture::new();
        cap1.snapshot_person(&conn, 10).unwrap();
        cap1.snapshot_person_faces(&conn, 10).unwrap();
        Person::rename_with_conn(&conn, 10, "Dad").unwrap();
        let id1 = undo_state.push(cap1.finish("test.db".into()));

        // Action 2: assign face 100 to brand-new person "Mom"
        let mut cap2 = FaceUndoCapture::new();
        cap2.snapshot_face_patch(&conn, 100, false).unwrap();
        cap2.snapshot_person(&conn, 10).unwrap();
        cap2.snapshot_rejections_for_face(&conn, 100).unwrap();
        let mom_id = Person::create_of_kind_with_conn(&conn, Some("Mom"), crate::t_sqlite::PersonKind::Person).unwrap();
        cap2.record_created_person(mom_id);
        let old = Face::assign_confirmed_with_conn(&mut conn, 100, mom_id).unwrap();
        if let Some(old_pid) = old {
            cap2.record_added_rejection(100, old_pid);
        }
        let id2 = undo_state.push(cap2.finish("test.db".into()));

        assert_eq!(undo_state.count("test.db"), 2);
        // Passing stale id1 while id2 is on top returns None (does not corrupt stack)
        assert!(undo_state.undo_with_conn(&mut conn, "test.db", Some(id1)).unwrap().is_none());

        // Undo Action 2 (Mom -> Dad)
        let r2 = undo_state.undo_with_conn(&mut conn, "test.db", Some(id2)).unwrap().unwrap();
        assert_eq!(r2.remaining_count, 1);
        let mom_exists: i64 = conn.query_row("SELECT COUNT(*) FROM persons WHERE id = ?1", params![mom_id], |r| r.get(0)).unwrap();
        assert_eq!(mom_exists, 0);
        let (p_id, confirmed): (Option<i64>, i64) = conn.query_row("SELECT person_id, confirmed FROM faces WHERE id = 100", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(p_id, Some(10));
        assert_eq!(confirmed, 1);
        let rej_count: i64 = conn.query_row("SELECT COUNT(*) FROM face_rejections", [], |r| r.get(0)).unwrap();
        assert_eq!(rej_count, 0);

        // Undo Action 1 (Dad -> Person 1, unconfirmed)
        let r1 = undo_state.undo_with_conn(&mut conn, "test.db", None).unwrap().unwrap();
        assert_eq!(r1.remaining_count, 0);
        let name: Option<String> = conn.query_row("SELECT name FROM persons WHERE id = 10", [], |r| r.get(0)).unwrap();
        let confirmed_after: i64 = conn.query_row("SELECT confirmed FROM faces WHERE id = 100", [], |r| r.get(0)).unwrap();
        assert_eq!(name.as_deref(), Some("Person 1"));
        assert_eq!(confirmed_after, 0);
    }
}
