//! Exports the competition as a competition file (ADR 0005), e.g. to save a
//! test instance's settings without club data. The import and
//! `--competition` take the file unchanged, and an export of the imported
//! file gives the same file again.
//!
//! In the file: the competition with its id, the features it sets, the
//! photos with their password, the logo and break image as SVG or URL, the sponsors, the colors it sets, the
//! categories with their ages, the heats, the finals (both with the jury
//! settings that differ from the default, and their jury sessions if split or
//! overridden) and the timeplan entries. Not in it: a raster image (only SVG fits
//! into the file; the header says so), default colors (an import keeps the
//! colors, like the logo, unless the file sets them), anything clubs
//! entered, bookings, fee waivers, users and roles, the act order, timeplan
//! progress, finals placements and the jury plan.

use crate::ids::{FinalId, HeatId, JuryUnitId};
use time::OffsetDateTime;

use crate::{
    act_type::ActType,
    competition::Competition,
    config::{
        Branding, CategoryConfig, CompetitionConfig, CompetitionFile, FinalConfig, HeatConfig,
        InfoBoardStateConfig, SponsorConfig, TimeplanEntryConfig,
    },
    finals,
    images::{self, Image, ImageUrl},
    info_board::{BoardBlock, BoardMode, DEFAULT_ENTRY_STATE},
    jury::{JuryUnitKind, UnitSettings},
    jury_sessions,
    logo::{Format, SvgLogo},
    timeplan::EntryKind,
};

/// Put in front of the exported file.
const HEADER: &str = "\
# Competition file exported from the database; the import and --competition
# take it unchanged. It contains the photo password, if there is one: share it
# only in trusted channels.

";

fn minutes(seconds: i64) -> f64 {
    seconds as f64 / 60.0
}

/// The current competition as a competition file.
pub struct Export {
    pub file: CompetitionFile,
    /// The raster images the file leaves out, e.g. "the logo (PNG)": only
    /// an SVG fits into the file.
    pub left_out: Vec<String>,
}

impl Export {
    /// The file's content, with a header on what's in it.
    pub fn content(&self) -> Result<String, String> {
        let note = if self.left_out.is_empty() {
            String::new()
        } else {
            format!(
                "# The file leaves out these raster images: only an SVG fits into it. An\n\
                 # import into this database keeps them; elsewhere, upload them again in\n\
                 # the admin UI.\n{}\n",
                self.left_out
                    .iter()
                    .map(|image| format!("# - {image}\n"))
                    .collect::<String>()
            )
        };
        Ok(format!("{HEADER}{note}{}", self.file.to_toml()?))
    }
}

/// The current competition as a competition file; `None` without one.
pub async fn export(conn: &mut sqlx::SqliteConnection) -> sqlx::Result<Option<Export>> {
    let Some(competition) = Competition::current(&mut *conn).await? else {
        return Ok(None);
    };
    let images = images::list(&mut *conn).await?;
    let mut left_out = Vec::new();
    let (mut logo_svg, mut logo_url) = (Branding::Keep, Branding::Keep);
    let (mut break_image_svg, mut break_image_url) = (Branding::Keep, Branding::Keep);
    let mut sponsors = Vec::new();
    for image in &images {
        match image.kind.as_str() {
            "logo" => {
                (logo_svg, logo_url) = source_of(conn, image, "the logo", &mut left_out).await?;
            }
            "break" => {
                (break_image_svg, break_image_url) =
                    source_of(conn, image, "the break image", &mut left_out).await?;
            }
            _ => {
                let label = format!("the sponsor {}", image.name);
                let (svg, url) = source_of(conn, image, &label, &mut left_out).await?;
                sponsors.push(SponsorConfig {
                    name: image.name.clone(),
                    link: image.link.clone(),
                    svg: svg.value().cloned(),
                    url: url.value().cloned(),
                });
            }
        }
    }

    let categories: Vec<CategoryConfig> = sqlx::query!(
        r#"
        SELECT
            name as "name!", description, act_type as "act_type: ActType",
            is_single_male, min_age, under_age, einfahrzeit_seconds,
            act_duration_seconds, judge_duration_seconds
        FROM categories ORDER BY "order", name
        "#
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| CategoryConfig {
        name: row.name,
        description: row.description,
        act_type: row.act_type,
        single_male: row.is_single_male,
        min_age: row.min_age,
        under_age: row.under_age,
        einfahrzeit_minutes: minutes(row.einfahrzeit_seconds),
        act_duration_minutes: minutes(row.act_duration_seconds),
        judge_duration_minutes: minutes(row.judge_duration_seconds),
    })
    .collect();

    // Only split or overridden units have Durchgänge in the file.
    let mut sessions = jury_sessions::sessions_for_file(&mut *conn).await?;

    let group_categories: Vec<String> = categories
        .iter()
        .filter(|c| c.act_type.is_group())
        .map(|c| c.name.clone())
        .collect();
    // In the order of their first category, empty ones last, as the admin
    // UI lists them.
    let mut heats = Vec::new();
    for row in sqlx::query!(
        r#"
        SELECT
            id as "id!: HeatId", name as "name!", code as "code!", description, threshold, skip,
            jury_registrable as "jury_registrable: bool", jury_deployments,
            jury_needed_technical, jury_needed_performance, jury_needed_dismounts,
            jury_reserve_technical, jury_reserve_performance, jury_reserve_dismounts
        FROM heats
        ORDER BY
            (SELECT MIN("order") FROM categories WHERE heat_id = heats.id) IS NULL,
            (SELECT MIN("order") FROM categories WHERE heat_id = heats.id),
            name
        "#
    )
    .fetch_all(&mut *conn)
    .await?
    {
        let categories = sqlx::query_scalar!(
            r#"SELECT name as "name!" FROM categories WHERE heat_id = ? ORDER BY "order", name"#,
            row.id
        )
        .fetch_all(&mut *conn)
        .await?;
        // Only a skip that differs from the default (groups skip, others
        // don't) goes into the file.
        let is_group = categories
            .first()
            .is_some_and(|first| group_categories.contains(first));
        let jury = UnitSettings {
            registrable: row.jury_registrable,
            deployments: row.jury_deployments,
            needed_technical: row.jury_needed_technical,
            needed_performance: row.jury_needed_performance,
            needed_dismounts: row.jury_needed_dismounts,
            reserve_technical: row.jury_reserve_technical,
            reserve_performance: row.jury_reserve_performance,
            reserve_dismounts: row.jury_reserve_dismounts,
        }
        .for_file(JuryUnitKind::Heat);
        heats.push(HeatConfig {
            name: row.name,
            code: Some(row.code),
            description: row.description,
            categories,
            threshold: Some(row.threshold),
            skip: (row.skip != is_group).then_some(row.skip),
            jury_registrable: jury[0].map(|v| v != 0),
            jury_deployments: jury[1],
            jury_needed_technical: jury[2],
            jury_needed_performance: jury[3],
            jury_needed_dismounts: jury[4],
            jury_reserve_technical: jury[5],
            jury_reserve_performance: jury[6],
            jury_reserve_dismounts: jury[7],
            jury_sessions: sessions
                .remove(&JuryUnitId::from(row.id))
                .unwrap_or_default(),
        });
    }

    let rows = sqlx::query!(
        r#"
        SELECT
            id as "id!: FinalId", name as "name!", code as "code!", description, act_type as "act_type: ActType",
            is_single_male, einfahrzeit_seconds, act_duration_seconds,
            judge_duration_seconds,
            jury_registrable as "jury_registrable: bool", jury_deployments,
            jury_needed_technical, jury_needed_performance, jury_needed_dismounts,
            jury_reserve_technical, jury_reserve_performance, jury_reserve_dismounts
        FROM finals ORDER BY "order", name
        "#
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut final_configs = Vec::with_capacity(rows.len());
    for row in rows {
        let heats = sqlx::query_scalar!(
            r#"
            SELECT heats.code as "heat!" FROM final_slots
            JOIN heats ON heats.id = final_slots.heat_id
            WHERE final_slots.final_id = ? ORDER BY position
            "#,
            row.id
        )
        .fetch_all(&mut *conn)
        .await?;
        let jury = UnitSettings {
            registrable: row.jury_registrable,
            deployments: row.jury_deployments,
            needed_technical: row.jury_needed_technical,
            needed_performance: row.jury_needed_performance,
            needed_dismounts: row.jury_needed_dismounts,
            reserve_technical: row.jury_reserve_technical,
            reserve_performance: row.jury_reserve_performance,
            reserve_dismounts: row.jury_reserve_dismounts,
        }
        .for_file(JuryUnitKind::Final);
        final_configs.push(FinalConfig {
            slots: finals::group_slots(heats.iter().map(String::as_str)),
            name: row.name,
            code: Some(row.code),
            description: row.description,
            act_type: row.act_type,
            single_male: row.is_single_male,
            einfahrzeit_minutes: minutes(row.einfahrzeit_seconds),
            act_duration_minutes: minutes(row.act_duration_seconds),
            judge_duration_minutes: minutes(row.judge_duration_seconds),
            jury_registrable: jury[0].map(|v| v != 0),
            jury_deployments: jury[1],
            jury_needed_technical: jury[2],
            jury_needed_performance: jury[3],
            jury_needed_dismounts: jury[4],
            jury_reserve_technical: jury[5],
            jury_reserve_performance: jury[6],
            jury_reserve_dismounts: jury[7],
            jury_sessions: sessions
                .remove(&JuryUnitId::from(row.id))
                .unwrap_or_default(),
        });
    }

    let mut info_board_states: Vec<InfoBoardStateConfig> = Vec::new();
    for row in sqlx::query!(
        r#"
        SELECT
            s.name,
            s.mode as "mode!: BoardMode",
            s.rotation_seconds,
            s.show_name as "show_name!: bool",
            s.show_sidebar as "show_sidebar!: bool",
            b.block as "block!: BoardBlock"
        FROM info_board_states s
        JOIN info_board_state_blocks b ON b.state_id = s.id
        ORDER BY s.name, b.position
        "#
    )
    .fetch_all(&mut *conn)
    .await?
    {
        if info_board_states
            .last()
            .is_none_or(|state| state.name != row.name)
        {
            info_board_states.push(InfoBoardStateConfig {
                name: row.name,
                mode: row.mode,
                rotation_seconds: row.rotation_seconds,
                blocks: Vec::new(),
                show_name: row.show_name,
                show_sidebar: row.show_sidebar,
            });
        }
        if let Some(state) = info_board_states.last_mut() {
            state.blocks.push(row.block);
        }
    }

    let timeplan = sqlx::query!(
        r#"
        SELECT
            kind as "kind: EntryKind",
            (SELECT name FROM categories WHERE categories.id = timeplan.category_id) as category,
            (SELECT code FROM finals WHERE finals.id = timeplan.final_id) as final_name,
            label, duration_seconds,
            einfahrzeit_seconds, internal,
            (SELECT name FROM info_board_states
                WHERE info_board_states.id = timeplan.info_board_state_id) as "state: String",
            earliest_start_time as "earliest_start_time: OffsetDateTime"
        FROM timeplan ORDER BY position, id
        "#
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| TimeplanEntryConfig {
        // Only a labelled start block needs its kind spelled out.
        kind: (row.kind == EntryKind::Acts && row.label.is_some()).then_some(EntryKind::Acts),
        category: row.category,
        final_name: row.final_name,
        label: row.label,
        duration_minutes: row.duration_seconds.map(minutes),
        einfahrzeit_minutes: row.einfahrzeit_seconds.map(minutes),
        info_board_state: row.state.filter(|name| name != DEFAULT_ENTRY_STATE),
        show_photos: None,
        internal: row.internal,
        earliest_start: row.earliest_start_time,
    })
    .collect();

    Ok(Some(Export {
        file: CompetitionFile {
            competition: CompetitionConfig {
                logo_svg,
                logo_url,
                break_image_svg,
                break_image_url,
                sponsors: (!sponsors.is_empty()).then_some(sponsors),
                ..CompetitionConfig::from(&competition)
            },
            categories,
            heats,
            finals: final_configs,
            info_board_states,
            timeplan,
        },
        left_out,
    }))
}

/// How the file gives an image: its URL, or an inline SVG, or not at all (a
/// raster image is noted in `left_out`).
async fn source_of(
    conn: &mut sqlx::SqliteConnection,
    image: &Image,
    label: &str,
    left_out: &mut Vec<String>,
) -> sqlx::Result<(Branding<SvgLogo>, Branding<ImageUrl>)> {
    if let Some(url) = &image.source_url {
        return Ok((
            Branding::Keep,
            url.parse().map_or(Branding::Keep, Branding::Set),
        ));
    }
    if !image.has_data {
        return Ok((Branding::Keep, Branding::Keep));
    }
    match images::load(&mut *conn, image.id)
        .await?
        .and_then(|stored| stored.svg())
    {
        Some(svg) => Ok((Branding::Set(svg), Branding::Keep)),
        None => {
            let format = image.format().map_or("raster", Format::name);
            left_out.push(format!("{label} ({format})"));
            Ok((Branding::Keep, Branding::Keep))
        }
    }
}
