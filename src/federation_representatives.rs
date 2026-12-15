//! Federation representatives (Verbandsvertreter/innen) of the video
//! qualification (#415): an event's own, and the ones system admins keep for
//! all events, in groups that events reference. A kept person can be in
//! several groups.

use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;
use utoipa::ToSchema;
use uuid::Uuid;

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
