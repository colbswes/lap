//! A reviewed pair is a separate operation from bulk duplicate deletion.
//! Keep the selected original and its media-specific data intact.
use crate::{
    t_cmds, t_photos_source as photos,
    t_sqlite::{self, AFile},
    t_utils,
};
use rusqlite::{Connection, params};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergePair {
    library_id: String,
    group_id: i64,
    visual_scope: Option<String>,
    keep_id: i64,
    other_id: i64,
    keep_path: String,
    other_path: String,
}

#[tauri::command]
pub async fn dedup_merge_pair(request: MergePair) -> Result<Vec<i64>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        t_cmds::with_current_library(&request.library_id, || {
            let mut conn = t_sqlite::open_conn()?;
            let (deleted, change) = merge_on(&mut conn, &request, dispose)?;
            photos::push_change(vec![request.keep_id], change);
            if !photos::is_photos_path(&request.other_path) {
                let path = request.other_path.as_str();
                if let Err(e) = crate::metadata::files::delete_orphans([Path::new(path)], false) {
                    eprintln!("Could not trash orphaned sidecar: {e}");
                }
                t_cmds::delete_unowned_aae([path], &[], false);
            }
            Ok(deleted)
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

const CHANGED: &str = "The duplicate pair changed. Review it again before merging.";

struct Original {
    path: String,
    asset: Option<String>,
    motion: Option<i64>,
}

fn original(conn: &Connection, id: i64, path: &str) -> Result<Original, String> {
    let (subtype, motion, linked): (Option<String>, Option<i64>, bool) = conn
        .query_row(
            "SELECT a.media_subtype, a.live_photo_video_id,
                EXISTS(SELECT 1 FROM afiles WHERE live_photo_video_id = a.id)
         FROM afiles a JOIN afolders f ON f.id=a.folder_id
         WHERE a.id=?1 AND f.path || '/' || a.name = ?2",
            params![id, path],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|_| CHANGED)?;
    if linked
        || subtype.as_deref() == Some("raw_jpeg_pair")
        || (subtype.as_deref() == Some("live_photo") && motion.is_none())
    {
        return Err(CHANGED.into());
    }
    let asset = if photos::is_photos_path(path) {
        let source = photos::lookup_in(conn, path)
            .map_err(|e| e.to_string())?
            .filter(|s| s.file_id == id && !s.live_video)
            .ok_or(CHANGED)?;
        if let Some(video) = motion {
            let valid: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM photos_source_files WHERE file_id=?1 AND asset_id=?2 AND live_video=1)",
                params![video,source.asset_id], |r| r.get(0)).map_err(|e|e.to_string())?;
            if !valid || subtype.as_deref() != Some("live_photo") {
                return Err(CHANGED.into());
            }
        }
        Some(source.asset_id)
    } else {
        // Standalone files only. Local RAW and Live pairs use the existing
        // component-aware review workflow.
        if motion.is_some() {
            return Err(CHANGED.into());
        }
        None
    };
    Ok(Original {
        path: path.into(),
        asset,
        motion,
    })
}

fn dispose(keep: &Original, other: &Original) -> Result<(), String> {
    let ids: Vec<_> = [keep.asset.clone(), other.asset.clone()]
        .into_iter()
        .flatten()
        .collect();
    if !ids.is_empty() {
        let assets = photos::list_by_ids(&ids, false)?;
        if !ids
            .iter()
            .all(|id| assets.iter().any(|asset| &asset.id == id))
        {
            return Err(CHANGED.into());
        }
    }
    for original in [keep, other] {
        if original.asset.is_none() && !t_utils::file_accessible(&original.path) {
            return Err("An original is unavailable.".into());
        }
    }
    if let Some(asset) = &other.asset {
        // PhotoKit confirms the whole asset, including its motion clip.
        if crate::t_apple_photos::delete_apple_photos_assets_by_uuids(std::slice::from_ref(asset))?
            != 1
        {
            return Err(CHANGED.into());
        }
    } else {
        if keep.asset.is_none()
            && std::fs::canonicalize(&keep.path).map_err(|e| e.to_string())?
                == std::fs::canonicalize(&other.path).map_err(|e| e.to_string())?
        {
            return Err(CHANGED.into());
        }
        t_utils::trash_path(&other.path)?;
    }
    Ok(())
}

fn merge_on(
    conn: &mut Connection,
    request: &MergePair,
    remove: impl FnOnce(&Original, &Original) -> Result<(), String>,
) -> Result<(Vec<i64>, photos::AssetChange), String> {
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let (keep, other) = (request.keep_id, request.other_id);
    let members = if request.visual_scope.is_some() {
        "SELECT i.file_id,i.is_keep FROM similarity_group_items i JOIN similarity_groups g ON g.id=i.group_id
         JOIN similarity_scans s ON s.id=g.scan_id WHERE i.group_id=?1 AND s.scope_key=?2"
    } else {
        "SELECT file_id,is_keep FROM duplicate_group_items WHERE group_id=?1 AND ?2 IS NULL"
    };
    let valid: bool = tx.query_row(&format!(
        "SELECT COUNT(*)=2 AND SUM(file_id=?3 AND is_keep=1)=1 AND SUM(file_id=?4 AND is_keep=0)=1 FROM ({members})"),
        params![request.group_id,request.visual_scope,keep,other], |r|r.get(0)).map_err(|e|e.to_string())?;
    if !valid || keep == other || request.keep_path == request.other_path {
        return Err(CHANGED.into());
    }
    let selected = original(&tx, keep, &request.keep_path)?;
    let discarded = original(&tx, other, &request.other_path)?;
    if let (Some(a), Some(b)) = (&selected.asset, &discarded.asset)
        && a.split('/').next() == b.split('/').next()
    {
        return Err(CHANGED.into());
    }
    if discarded.motion.is_some() && selected.motion.is_none() {
        return Err("Keep the Live Photo to preserve its motion clip.".into());
    }
    let change = combine(&tx, keep, other).map_err(|e| e.to_string())?;
    let mut deleted = vec![other];
    if let (Some(k), Some(d)) = (selected.motion, discarded.motion) {
        combine(&tx, k, d).map_err(|e| e.to_string())?;
        deleted.push(d);
    }
    if request.visual_scope.is_none() {
        crate::t_dedup::transfer_similarity_membership_on(&tx, keep, other)?;
    }
    // Stage all catalog writes first. Cancellation or trash failure rolls them
    // back, and a failed metadata write never reaches the original.
    if AFile::batch_delete_on(&tx, &deleted)? != deleted.len() {
        return Err(CHANGED.into());
    }
    remove(&selected, &discarded)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok((deleted, change))
}

fn combine(conn: &Connection, keep: i64, other: i64) -> rusqlite::Result<photos::AssetChange> {
    let change = conn.query_row(
        "SELECT CASE WHEN k.is_favorite IS NULL THEN d.is_favorite END,
                CASE WHEN k.gps_latitude IS NULL AND k.gps_longitude IS NULL THEN d.gps_latitude END,
                d.gps_longitude FROM afiles k, afiles d WHERE k.id=?1 AND d.id=?2",
        [keep,other], |r| Ok(photos::AssetChange {
            favorite:r.get(0)?,
            location:r.get::<_,Option<f64>>(1)?.zip(r.get(2)?).map(Some),
        }))?;
    for sql in [
        "INSERT OR IGNORE INTO afile_tags(file_id,tag_id) SELECT ?1,tag_id FROM afile_tags WHERE file_id=?2",
        "INSERT OR IGNORE INTO afile_artists(file_id,artist_id) SELECT ?1,artist_id FROM afile_artists WHERE file_id=?2",
        "INSERT OR IGNORE INTO acollections_files(file_id,collection_id,added_at) SELECT ?1,collection_id,added_at FROM acollections_files WHERE file_id=?2",
        "UPDATE afiles AS k SET
            has_tags=EXISTS(SELECT 1 FROM afile_tags WHERE file_id=k.id),
            is_favorite=COALESCE(k.is_favorite,d.is_favorite),
            comments=COALESCE(NULLIF(k.comments,''),d.comments),
            e_title=COALESCE(NULLIF(k.e_title,''),d.e_title),
            e_headline=COALESCE(NULLIF(k.e_headline,''),d.e_headline),
            e_description=COALESCE(NULLIF(k.e_description,''),d.e_description),
            e_artist=COALESCE(NULLIF(k.e_artist,''),d.e_artist),
            e_copyright=COALESCE(NULLIF(k.e_copyright,''),d.e_copyright)
         FROM afiles d WHERE k.id=?1 AND d.id=?2",
        "UPDATE afiles AS k SET gps_latitude=d.gps_latitude,gps_longitude=d.gps_longitude,gps_altitude=d.gps_altitude,
             geo_name=d.geo_name,geo_admin1=d.geo_admin1,geo_admin2=d.geo_admin2,geo_cc=d.geo_cc
         FROM afiles d WHERE k.id=?1 AND d.id=?2 AND k.gps_latitude IS NULL AND k.gps_longitude IS NULL
             AND d.gps_latitude IS NOT NULL AND d.gps_longitude IS NOT NULL",
    ] {
        conn.execute(sql,[keep,other])?;
    }
    Ok(change)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (Connection, MergePair) {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("
            PRAGMA foreign_keys=ON;
            CREATE TABLE afolders(id PRIMARY KEY,path);
            INSERT INTO afolders VALUES(1,'/.lap-apple-photos/1');
            CREATE TABLE afiles(id INTEGER PRIMARY KEY,folder_id DEFAULT 1,name,media_subtype,live_photo_video_id,
                comments,is_favorite,has_tags,e_title,e_headline,e_description,e_artist,e_copyright,
                gps_latitude,gps_longitude,gps_altitude,geo_name,geo_admin1,geo_admin2,geo_cc);
            INSERT INTO afiles(id,name,media_subtype,live_photo_video_id,comments,is_favorite,e_title,gps_latitude,gps_longitude)
                VALUES(1,'a','live_photo',3,'mine',0,NULL,NULL,NULL),(2,'b','live_photo',4,'theirs',1,'title',35,-83),
                      (3,'a.mov',NULL,NULL,NULL,NULL,NULL,NULL,NULL),(4,'b.mov',NULL,NULL,'motion',NULL,NULL,NULL,NULL);
            CREATE TABLE photos_source_files(file_id REFERENCES afiles ON DELETE CASCADE,asset_id,live_video,modified DEFAULT 1);
            INSERT INTO photos_source_files(file_id,asset_id,live_video) VALUES(1,'first',0),(2,'second',0),(3,'first',1),(4,'second',1);
            CREATE TABLE athumbs(file_id);
            CREATE TABLE afile_tags(file_id REFERENCES afiles ON DELETE CASCADE,tag_id,PRIMARY KEY(file_id,tag_id));
            CREATE TABLE afile_artists(file_id REFERENCES afiles ON DELETE CASCADE,artist_id,PRIMARY KEY(file_id,artist_id));
            CREATE TABLE acollections_files(file_id REFERENCES afiles ON DELETE CASCADE,collection_id,added_at,PRIMARY KEY(file_id,collection_id));
            INSERT INTO afile_tags VALUES(1,1),(2,1),(2,2);
            INSERT INTO afile_artists VALUES(2,5);
            INSERT INTO acollections_files VALUES(1,7,10),(2,7,20),(2,8,30);
            CREATE TABLE similarity_scans(id,scope_key);
            CREATE TABLE similarity_groups(id,scan_id);
            CREATE TABLE similarity_group_items(group_id,file_id REFERENCES afiles ON DELETE CASCADE,is_keep);
            INSERT INTO similarity_scans VALUES(1,'library|exact');
            INSERT INTO similarity_groups VALUES(9,1);
            INSERT INTO similarity_group_items VALUES(9,1,1),(9,2,0);
            CREATE TABLE duplicate_group_items(group_id,file_id REFERENCES afiles ON DELETE CASCADE,is_keep);
            INSERT INTO duplicate_group_items VALUES(9,1,1),(9,2,0);
        ").unwrap();
        (
            c,
            MergePair {
                library_id: "test".into(),
                group_id: 9,
                visual_scope: Some("library|exact".into()),
                keep_id: 1,
                other_id: 2,
                keep_path: "/.lap-apple-photos/1/a".into(),
                other_path: "/.lap-apple-photos/1/b".into(),
            },
        )
    }

    fn count(c: &Connection, sql: &str) -> i64 {
        c.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn merge_preserves_chosen_live_pair_and_combines_catalog_details() {
        let (mut c, req) = fixture();
        let (ids, change) = merge_on(&mut c, &req, |k, d| {
            assert_eq!(k.asset.as_deref(), Some("first"));
            assert_eq!(d.asset.as_deref(), Some("second"));
            Ok(())
        })
        .unwrap();
        assert_eq!(ids, [2, 4]);
        assert_eq!(change.favorite, None);
        assert_eq!(change.location, Some(Some((35., -83.))));
        assert_eq!(
            count(
                &c,
                "SELECT count(*) FROM afiles WHERE id=1 AND live_photo_video_id=3 AND comments='mine' AND is_favorite=0 AND e_title='title' AND has_tags=1"
            ),
            1
        );
        assert_eq!(
            count(
                &c,
                "SELECT count(*) FROM afiles WHERE id=3 AND comments='motion'"
            ),
            1
        );
        assert_eq!(
            count(&c, "SELECT count(*) FROM afile_tags WHERE file_id=1"),
            2
        );
        assert_eq!(
            count(&c, "SELECT count(*) FROM afile_artists WHERE file_id=1"),
            1
        );
        assert_eq!(
            count(
                &c,
                "SELECT sum(added_at) FROM acollections_files WHERE file_id=1"
            ),
            40
        );
        assert_eq!(count(&c, "SELECT count(*) FROM afiles"), 2);
    }

    #[test]
    fn cancelling_photos_rolls_back_all_changes() {
        let (mut c, req) = fixture();
        assert!(merge_on(&mut c, &req, |_, _| Err("cancelled".into())).is_err());
        assert_eq!(count(&c, "SELECT count(*) FROM afiles"), 4);
        assert_eq!(
            count(&c, "SELECT count(*) FROM afile_tags WHERE file_id=1"),
            1
        );
        assert_eq!(
            count(
                &c,
                "SELECT count(*) FROM afiles WHERE id=1 AND e_title IS NULL"
            ),
            1
        );
    }

    #[test]
    fn changed_selection_group_or_companion_never_reaches_trash() {
        for sql in [
            "UPDATE similarity_group_items SET is_keep=1-is_keep",
            "INSERT INTO similarity_group_items VALUES(9,3,0)",
            "UPDATE similarity_scans SET scope_key='new'",
            "UPDATE afiles SET name='changed' WHERE id=2",
            "UPDATE afiles SET live_photo_video_id=3 WHERE id=2",
            "UPDATE photos_source_files SET asset_id='first'",
        ] {
            let (mut c, req) = fixture();
            c.execute_batch(sql).unwrap();
            assert!(merge_on(&mut c, &req, |_, _| panic!("unsafe removal")).is_err());
        }
    }

    #[test]
    fn binary_pair_keeps_the_second_file_when_selected() {
        let (mut c, mut req) = fixture();
        c.execute_batch(
            "UPDATE duplicate_group_items SET is_keep=1-is_keep;
            UPDATE afolders SET path='/local';
            UPDATE afiles SET media_subtype=NULL,live_photo_video_id=NULL;
            DELETE FROM photos_source_files;",
        )
        .unwrap();
        req.visual_scope = None;
        req.keep_id = 2;
        req.other_id = 1;
        req.keep_path = "/local/b".into();
        req.other_path = "/local/a".into();
        let (ids, _) = merge_on(&mut c, &req, |k, d| {
            assert_eq!(k.path, "/local/b");
            assert_eq!(d.path, "/local/a");
            Ok(())
        })
        .unwrap();
        assert_eq!(ids, [1]);
        assert_eq!(
            count(
                &c,
                "SELECT count(*) FROM afiles WHERE id=2 AND comments='theirs' AND gps_latitude=35"
            ),
            1
        );
        assert_eq!(
            count(&c, "SELECT count(*) FROM duplicate_group_items"),
            0
        );
    }

    #[test]
    fn merging_pair_dissolves_stored_group_without_rescan() {
        let (mut c, req) = fixture();
        let (ids, _) = merge_on(&mut c, &req, |_, _| Ok(())).unwrap();
        assert_eq!(ids, [2, 4]);
        assert_eq!(count(&c, "SELECT count(*) FROM similarity_groups"), 0);
        assert_eq!(count(&c, "SELECT count(*) FROM similarity_group_items"), 0);
    }
}
