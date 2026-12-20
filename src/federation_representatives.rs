//! Federation representatives (Verbandsvertreter/innen) of the video
//! qualification (#415): an event's own, and the ones system admins keep for
//! all events, in groups that events reference. A kept person can be in
//! several groups.

use serde::{Deserialize, Serialize};
use sqlx::{SqliteConnection, SqlitePool};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::reloadable_sqlite::begin_write;

/// A federation representative: clubs see them, and the workflow's mails go
/// to the address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Representative {
    pub name: String,
    pub email: String,
    /// E.g. the federation they belong to; may be empty.
    #[serde(default)]
    pub label: String,
}

/// A representative kept by the system admins, for groups.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StoredRepresentative {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub label: String,
}

/// A named group of representatives, e.g. a country's. A person can be in
/// several groups.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RepresentativeGroup {
    pub id: Uuid,
    pub name: String,
    /// Ids of [`StoredRepresentative`]s.
    pub members: Vec<Uuid>,
}

/// The representatives and groups the system admins keep.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct FederationRepresentatives {
    /// By name.
    pub representatives: Vec<StoredRepresentative>,
    /// By name.
    pub groups: Vec<RepresentativeGroup>,
    /// The preset groups system admins can import.
    pub presets: &'static [Preset],
}

/// Trims the texts and drops rows left completely empty.
pub fn normalize(list: &mut Vec<Representative>) {
    for r in list.iter_mut() {
        r.name = r.name.trim().to_string();
        r.email = r.email.trim().to_string();
        r.label = r.label.trim().to_string();
    }
    list.retain(|r| !r.name.is_empty() || !r.email.is_empty() || !r.label.is_empty());
}

/// The problems of a list of contacts: each needs a name and an address the
/// mailer can send to, each address once (case-insensitive).
pub fn contact_errors<'a>(contacts: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<String> {
    let mut errors = vec![];
    let mut seen = std::collections::HashSet::new();
    for (name, email) in contacts {
        if name.is_empty() {
            errors.push(format!("Für {email} fehlt der Name."));
        }
        if email.parse::<lettre::Address>().is_err() {
            errors.push(format!("{email} ist keine gültige E-Mail-Adresse."));
        } else if !seen.insert(email.to_lowercase()) {
            errors.push(format!("{email} steht doppelt in der Liste."));
        }
    }
    errors
}

/// Every kept representative and group.
pub async fn load(conn: &mut SqliteConnection) -> sqlx::Result<FederationRepresentatives> {
    let representatives = sqlx::query_as!(
        StoredRepresentative,
        r#"SELECT id as "id!: Uuid", name, email, label
        FROM federation_representatives ORDER BY name, email"#
    )
    .fetch_all(&mut *conn)
    .await?;
    let groups = sqlx::query!(
        r#"SELECT id as "id!: Uuid", name FROM federation_representative_groups ORDER BY name"#
    )
    .fetch_all(&mut *conn)
    .await?;
    let members = sqlx::query!(
        r#"SELECT m.group_id as "group_id!: Uuid", m.representative_id as "representative_id!: Uuid"
        FROM federation_representative_group_members m
        JOIN federation_representatives r ON r.id = m.representative_id
        ORDER BY r.name, r.email"#
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(FederationRepresentatives {
        presets: PRESETS,
        representatives,
        groups: groups
            .into_iter()
            .map(|g| RepresentativeGroup {
                members: members
                    .iter()
                    .filter(|m| m.group_id == g.id)
                    .map(|m| m.representative_id)
                    .collect(),
                id: g.id,
                name: g.name,
            })
            .collect(),
    })
}

/// A group the setup can add, e.g. the contacts of an official form.
#[derive(Debug, Serialize, ToSchema)]
pub struct Preset {
    pub name: &'static str,
    pub members: &'static [PresetMember],
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PresetMember {
    pub name: &'static str,
    pub email: &'static str,
    pub label: &'static str,
}

/// The preset groups; the setup offers each one, unticked, and system admins
/// can import them later.
pub const PRESETS: &[Preset] = &[Preset {
    // The contacts of the official application form (Antrag auf eine
    // Videoqualifikation im Einrad Freestyle, Stand 09.06.2026).
    name: "Deutschland",
    members: &[
        PresetMember {
            name: "Tamara Bischoff",
            email: "tamara.bischoff@gmx.net",
            label: "Freestylebeauftragte german cycling",
        },
        PresetMember {
            name: "Lisa Koehler",
            email: "lisa.koehler@mail.de",
            label: "Freestylebeauftragte EVD",
        },
        PresetMember {
            name: "Marvin Janßen",
            email: "marvin.janssen@rkbsoli.org",
            label: "Freestylebeauftragter RKB",
        },
    ],
}];

/// Adds the preset group `name` with its members, see [`add_group`]. False
/// if there's no such preset.
pub async fn add_preset(db: &SqlitePool, name: &str) -> sqlx::Result<bool> {
    let Some(preset) = PRESETS.iter().find(|p| p.name == name) else {
        return Ok(false);
    };
    let members: Vec<_> = preset
        .members
        .iter()
        .map(|m| (m.name, m.email, m.label))
        .collect();
    add_group(db, preset.name, &members).await?;
    Ok(true)
}

/// Adds the group `name` with `members` (name, address, label). People or a
/// group that already exist (by address or name) are kept as they are, so
/// adding again changes nothing.
pub async fn add_group(
    db: &SqlitePool,
    name: &str,
    members: &[(&str, &str, &str)],
) -> sqlx::Result<()> {
    let mut tx = begin_write(db).await?;
    let new_group = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO federation_representative_groups (id, name) VALUES (?, ?)
        ON CONFLICT (name) DO NOTHING",
        new_group,
        name
    )
    .execute(&mut *tx)
    .await?;
    for &(person, email, label) in members {
        let new_person = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO federation_representatives (id, name, email, label) VALUES (?, ?, ?, ?)
            ON CONFLICT (email) DO NOTHING",
            new_person,
            person,
            email,
            label
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "INSERT OR IGNORE INTO federation_representative_group_members (group_id, representative_id)
            SELECT g.id, r.id FROM federation_representative_groups g, federation_representatives r
            WHERE g.name = ? AND r.email = ?",
            name,
            email
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}
