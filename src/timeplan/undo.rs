//! Taking back the last change of the timeplan (ADR 0047): the commands that
//! change it save the rows of `timeplan` and `timeplan_slots` before and
//! after, in their own transaction.
//!
//! The snapshot names every column of both tables (a test fails on one that is
//! missing), and the progress of acts and finalist slots, which undo compares
//! but never writes back.

use sqlx::SqliteConnection;

use crate::ids::UserId;

/// The timeplan as stored, as JSON.
pub async fn snapshot(db: &mut SqliteConnection) -> sqlx::Result<String> {
    sqlx::query_scalar!(
        r#"
        SELECT json_object(
            'timeplan', json((SELECT json_group_array(json(o)) FROM (
                SELECT json_object(
                    'id', id,
                    'earliest_start_time', earliest_start_time,
                    'duration_seconds', duration_seconds,
                    'label', label,
                    'category_id', nullif(hex(category_id), ''),
                    'started_at', started_at,
                    'ended_at', ended_at,
                    'position', position,
                    'kind', kind,
                    'einfahrzeit_seconds', einfahrzeit_seconds,
                    'info_board_state_id', nullif(hex(info_board_state_id), ''),
                    'internal', internal,
                    'final_id', nullif(hex(final_id), '')
                ) AS o FROM timeplan ORDER BY id
            ))),
            'timeplan_slots', json((SELECT json_group_array(json(o)) FROM (
                SELECT json_object(
                    'id', id,
                    'timeplan_id', timeplan_id,
                    'position', position,
                    'act_id', nullif(hex(act_id), ''),
                    'label', label,
                    'duration_seconds', duration_seconds,
                    'started_at', started_at,
                    'ended_at', ended_at,
                    'heat_id', nullif(hex(heat_id), ''),
                    'number', number,
                    'in_final', in_final,
                    'rerun', rerun,
                    'music_started_at', music_started_at,
                    'info_board_state_id', nullif(hex(info_board_state_id), '')
                ) AS o FROM timeplan_slots ORDER BY id
            ))),
            'acts', json((SELECT json_group_array(json(o)) FROM (
                SELECT json_array(hex(id), started_at, ended_at, music_started_at) AS o
                FROM acts
                WHERE coalesce(started_at, ended_at, music_started_at) IS NOT NULL
                ORDER BY id
            ))),
            'final_slots', json((SELECT json_group_array(json(o)) FROM (
                SELECT json_array(
                    hex(final_id), hex(heat_id), number, started_at, ended_at, music_started_at
                ) AS o
                FROM final_slots
                WHERE coalesce(started_at, ended_at, music_started_at) IS NOT NULL
                ORDER BY final_id, heat_id, number
            )))
        ) as "snapshot!: String"
        "#
    )
    .fetch_one(db)
    .await
}

/// Saves a change made since the `before` snapshot as the one to take back.
/// A change of nothing keeps the last one. Returns whether it saved one.
pub async fn record(db: &mut SqliteConnection, user: UserId, before: &str) -> sqlx::Result<bool> {
    let after = snapshot(&mut *db).await?;
    if after == before {
        return Ok(false);
    }
    sqlx::query!(
        r#"
        INSERT OR REPLACE INTO timeplan_undo (id, user_id, "before", "after")
        VALUES (1, ?, ?, ?)
        "#,
        user,
        before,
        after
    )
    .execute(db)
    .await?;
    Ok(true)
}

/// Writes the rows of a snapshot back, with their ids. Entries that still
/// exist keep their progress.
pub async fn restore(db: &mut SqliteConnection, snapshot: &str) -> sqlx::Result<()> {
    // Slots first: their unique indexes would clash, and entries to delete
    // would take them along.
    sqlx::query!("DELETE FROM timeplan_slots")
        .execute(&mut *db)
        .await?;
    sqlx::query!(
        "DELETE FROM timeplan
        WHERE id NOT IN (SELECT value ->> 'id' FROM json_each(?, '$.timeplan'))",
        snapshot
    )
    .execute(&mut *db)
    .await?;
    sqlx::query!(
        r#"
        INSERT INTO timeplan (
            id, earliest_start_time, duration_seconds, label, category_id, started_at, ended_at,
            position, kind, einfahrzeit_seconds, info_board_state_id, internal, final_id
        )
        SELECT
            value ->> 'id', value ->> 'earliest_start_time', value ->> 'duration_seconds',
            value ->> 'label', unhex(value ->> 'category_id'), value ->> 'started_at',
            value ->> 'ended_at', value ->> 'position', value ->> 'kind',
            value ->> 'einfahrzeit_seconds', unhex(value ->> 'info_board_state_id'),
            value ->> 'internal', unhex(value ->> 'final_id')
        FROM json_each(?, '$.timeplan') WHERE true
        ON CONFLICT (id) DO UPDATE SET
            earliest_start_time = excluded.earliest_start_time,
            duration_seconds = excluded.duration_seconds,
            label = excluded.label,
            category_id = excluded.category_id,
            position = excluded.position,
            kind = excluded.kind,
            einfahrzeit_seconds = excluded.einfahrzeit_seconds,
            info_board_state_id = excluded.info_board_state_id,
            internal = excluded.internal,
            final_id = excluded.final_id
        "#,
        snapshot
    )
    .execute(&mut *db)
    .await?;
    sqlx::query!(
        r#"
        INSERT INTO timeplan_slots (
            id, timeplan_id, position, act_id, label, duration_seconds, started_at, ended_at,
            heat_id, number, in_final, rerun, music_started_at, info_board_state_id
        )
        SELECT
            value ->> 'id', value ->> 'timeplan_id', value ->> 'position',
            unhex(value ->> 'act_id'), value ->> 'label', value ->> 'duration_seconds',
            value ->> 'started_at', value ->> 'ended_at', unhex(value ->> 'heat_id'),
            value ->> 'number', value ->> 'in_final', value ->> 'rerun',
            value ->> 'music_started_at', unhex(value ->> 'info_board_state_id')
        FROM json_each(?, '$.timeplan_slots')
        "#,
        snapshot
    )
    .execute(db)
    .await?;
    Ok(())
}
