//! Roles of the organizer team and the permissions they grant (ADR 0003).
//!
//! Roles are fixed in code and granted to users, several per user. Handlers
//! never ask for a role: they require a permission through
//! [`Granted`](crate::http_server::extractor::auth::Granted), e.g.
//! `Granted<permit::ManagePayments>`. Club-side access doesn't go through
//! roles; it follows the user's club and a group's owner club.

use crate::ids::UserId;
use std::collections::HashMap;

use sqlx::SqlitePool;

/// What a user may do on the organizer side.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    serde::Serialize,
    serde::Deserialize,
    sqlx::Type,
    utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum Role {
    /// Veranstalter, the host club: runs the competition and grants roles,
    /// but has no say over the system itself.
    Organizer,
    /// Systemadmin: the operator of the server; everything, including what
    /// is only for the system (see [`Permission::ManageSystem`]).
    SystemAdmin,
    /// Helps clubs: acts for any club like the Organizer, but sees nothing else.
    Support,
    /// Juryleitung: the jury and the results.
    JuryLead,
    /// Kasse: payments and fee waivers.
    Treasurer,
    /// The check-in desk.
    CheckIn,
    /// Musiksteuerung: playback and the live timeplan.
    MusicControl,
    /// The announcer's screen.
    Moderation,
    /// Musikprüfung: marks songs as checked.
    MusicCheck,
    /// Fotograf: sees the event like the moderation and manages the photos
    /// of the acts.
    Photographer,
}

impl Role {
    /// Every role. Each one needs a demo user in `demo-data.toml` (ADR 0034).
    pub const ALL: [Role; 10] = [
        Role::Organizer,
        Role::SystemAdmin,
        Role::Support,
        Role::JuryLead,
        Role::Treasurer,
        Role::CheckIn,
        Role::MusicControl,
        Role::Moderation,
        Role::MusicCheck,
        Role::Photographer,
    ];
}

// Never called: it stops compiling when a role is added, as the reminder to
// list the role in `Role::ALL` and to give it a demo user (ADR 0034).
const _: fn(Role) = |role| match role {
    Role::Organizer
    | Role::SystemAdmin
    | Role::Support
    | Role::JuryLead
    | Role::Treasurer
    | Role::CheckIn
    | Role::MusicControl
    | Role::Moderation
    | Role::MusicCheck
    | Role::Photographer => {}
};

pub trait Permit {
    const PERMISSION: Permission;
}

macro_rules! permissions {
    ($($(#[doc = $doc:literal])* $name:ident,)*) => {
        /// Something a handler requires; see [`Role::permissions`].
        #[derive(
            Debug,
            Clone,
            Copy,
            PartialEq,
            Eq,
            PartialOrd,
            Ord,
            Hash,
            serde::Serialize,
            utoipa::ToSchema,
        )]
        #[serde(rename_all = "snake_case")]
        pub enum Permission {
            $($(#[doc = $doc])* $name,)*
        }

        impl Permission {
            pub const ALL: &[Permission] = &[$(Permission::$name,)*];
        }

        /// A type per [`Permission`], for
        /// [`Granted`](crate::http_server::extractor::auth::Granted).
        pub mod permit {
            $(
                $(#[doc = $doc])*
                #[derive(Debug)]
                pub struct $name;

                impl super::Permit for $name {
                    const PERMISSION: super::Permission = super::Permission::$name;
                }
            )*
        }
    };
}

permissions! {
    /// See users and grant roles.
    ManageUsers,
    /// List, download, create, delete, check and restore database backups;
    /// the songs a restore leaves missing; re-normalize the loudness of all
    /// songs. System only.
    ManageBackups,
    /// Categories, the timeplan, finals and the order of acts; publishing
    /// the start list and the timeplan.
    PlanCompetition,
    /// The competition itself: import, edit and export it (ADR 0005).
    ManageCompetition,
    /// Every club's registration, also after the Meldeschluss: withdrawals,
    /// pairs across clubs, replacing riders.
    ManageRegistrations,
    /// Riders' birthdates and ages, also of other clubs.
    ViewBirthdates,
    /// Record bookings and payments, read the payment log and waive the fee
    /// of withdrawn acts.
    ManagePayments,
    /// The list of clubs.
    ViewClubs,
    /// Every club's balance: amount due, paid, open or overpaid.
    ViewClubBalances,
    /// The club contacts and club representatives with their emails.
    ViewClubContacts,
    /// Every rider with their club and starts, without birthdates.
    ViewRiders,
    /// Jury units, judges, the Juryplan and credited deployments.
    ManageJury,
    /// Finals placements and publishing them.
    ManageResults,
    /// Check riders in and see who is.
    CheckIn,
    /// The medals and trophies to prepare.
    ViewMedals,
    /// Playback, the live timeplan and award ceremonies, and whether an act
    /// plays its original or its normalized song.
    ControlMusic,
    /// The moderation screen.
    ViewModeration,
    /// What plays now: the song and its position. Its volume is only for
    /// those who [`ControlMusic`](Permission::ControlMusic).
    ViewPlayback,
    /// Internal timeplan entries (Interner Zeitplaneintrag).
    ViewInternalEntries,
    /// The start list and the timeplan before an admin published them.
    ViewUnpublishedStartlist,
    /// Mark songs as checked, choose whether an act plays its original or its
    /// normalized song, and re-normalize one song.
    CheckSongs,
    /// Send club mails (Rundmail) and read the ones sent.
    MailClubs,
    /// The photos of the acts.
    ManageActPhotos,
    /// Hide photos from the info board, or show them again.
    HidePhotos,
    /// The system itself, not the competition: reload the database, create or
    /// import the first competition. Only the Systemadmin has it.
    ManageSystem,
}

impl Permission {
    /// Permissions only the Systemadmin has.
    pub const SYSTEM_ONLY: &[Permission] = &[Permission::ManageSystem, Permission::ManageBackups];
}

/// [`Permission::ALL`] without [`Permission::SYSTEM_ONLY`], spelled out as
/// `Role::permissions` returns a slice; the tests check it is that.
const ORGANIZER: [Permission; Permission::ALL.len() - Permission::SYSTEM_ONLY.len()] = {
    let mut out = [Permission::ManageUsers; Permission::ALL.len() - Permission::SYSTEM_ONLY.len()];
    let (mut i, mut n) = (0, 0);
    while i < Permission::ALL.len() {
        let p = Permission::ALL[i];
        let mut system = false;
        let mut j = 0;
        while j < Permission::SYSTEM_ONLY.len() {
            system |= Permission::SYSTEM_ONLY[j] as u8 == p as u8;
            j += 1;
        }
        if !system {
            out[n] = p;
            n += 1;
        }
        i += 1;
    }
    out
};

impl Role {
    #[must_use]
    pub fn permissions(self) -> &'static [Permission] {
        use Permission as P;
        match self {
            Role::SystemAdmin => Permission::ALL,
            Role::Organizer => &ORGANIZER,
            // The jury lead follows the event on the moderation screen and
            // prepares the medals for the results.
            Role::JuryLead => &[
                P::ViewClubs,
                P::ViewClubContacts,
                P::ManageJury,
                P::ManageResults,
                P::ViewMedals,
                P::ViewModeration,
                P::ViewPlayback,
                P::ViewInternalEntries,
                P::ViewUnpublishedStartlist,
                P::MailClubs,
            ],
            Role::Treasurer => &[
                P::ManagePayments,
                P::ViewClubs,
                P::ViewClubBalances,
                P::ViewClubContacts,
                P::ViewRiders,
                P::MailClubs,
            ],
            // Birthdates for the ID and age check at the desk.
            Role::CheckIn => &[
                P::ViewClubs,
                P::ViewClubBalances,
                P::ViewRiders,
                P::ViewBirthdates,
                P::CheckIn,
                P::ViewMedals,
            ],
            // The music control checks in riders who show up at the start.
            Role::MusicControl => &[
                P::CheckIn,
                P::ControlMusic,
                P::ViewModeration,
                P::ViewPlayback,
                P::ViewInternalEntries,
                P::ViewUnpublishedStartlist,
                P::ManageActPhotos,
                P::HidePhotos,
            ],
            Role::Moderation => &[
                P::ViewModeration,
                P::ViewPlayback,
                P::ViewInternalEntries,
                P::ViewUnpublishedStartlist,
            ],
            // Checks the music before the start list is published.
            Role::MusicCheck => &[P::ViewPlayback, P::ViewUnpublishedStartlist, P::CheckSongs],
            // Photographs the acts; no write access besides their photos.
            Role::Photographer => &[
                P::ViewModeration,
                P::ViewPlayback,
                P::ViewInternalEntries,
                P::ViewUnpublishedStartlist,
                P::ManageActPhotos,
                P::HidePhotos,
            ],
            // Enters registrations for clubs, also after the Meldeschluss.
            Role::Support => &[
                P::ManageRegistrations,
                P::ViewClubs,
                P::ViewClubContacts,
                P::ViewRiders,
                P::ViewBirthdates,
            ],
        }
    }
}

/// The permissions `roles` grant together, sorted.
#[must_use]
pub fn permissions_of(roles: &[Role]) -> Vec<Permission> {
    let mut permissions: Vec<_> = roles
        .iter()
        .flat_map(|r| r.permissions())
        .copied()
        .collect();
    permissions.sort_unstable();
    permissions.dedup();
    permissions
}

/// A user's roles, sorted.
pub async fn roles_of(db: &SqlitePool, user_id: UserId) -> sqlx::Result<Vec<Role>> {
    let mut roles = sqlx::query_scalar!(
        r#"SELECT role as "role: Role" FROM user_roles WHERE user_id = ?"#,
        user_id
    )
    .fetch_all(db)
    .await?;
    roles.sort_unstable();
    Ok(roles)
}

/// Every user's roles, sorted; users without roles are missing.
pub async fn all_roles(db: &SqlitePool) -> sqlx::Result<HashMap<UserId, Vec<Role>>> {
    let rows = sqlx::query!(
        r#"SELECT user_id as "user_id: UserId", role as "role: Role" FROM user_roles"#
    )
    .fetch_all(db)
    .await?;
    let mut roles: HashMap<UserId, Vec<Role>> = HashMap::new();
    for row in rows {
        roles.entry(row.user_id).or_default().push(row.role);
    }
    for user_roles in roles.values_mut() {
        user_roles.sort_unstable();
    }
    Ok(roles)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Permission as P;

    #[test]
    fn each_role_grants_what_the_role_table_says() {
        let table = [
            (
                Role::JuryLead,
                vec![
                    P::ViewClubs,
                    P::ViewClubContacts,
                    P::ManageJury,
                    P::ManageResults,
                    P::ViewMedals,
                    P::ViewModeration,
                    P::ViewPlayback,
                    P::ViewInternalEntries,
                    P::ViewUnpublishedStartlist,
                    P::MailClubs,
                ],
            ),
            (
                Role::Treasurer,
                vec![
                    P::ManagePayments,
                    P::ViewClubs,
                    P::ViewClubBalances,
                    P::ViewClubContacts,
                    P::ViewRiders,
                    P::MailClubs,
                ],
            ),
            (
                Role::CheckIn,
                vec![
                    P::ViewBirthdates,
                    P::ViewClubs,
                    P::ViewClubBalances,
                    P::ViewRiders,
                    P::CheckIn,
                    P::ViewMedals,
                ],
            ),
            (
                Role::MusicControl,
                vec![
                    P::CheckIn,
                    P::ControlMusic,
                    P::ViewModeration,
                    P::ViewPlayback,
                    P::ViewInternalEntries,
                    P::ViewUnpublishedStartlist,
                    P::ManageActPhotos,
                    P::HidePhotos,
                ],
            ),
            (
                Role::Moderation,
                vec![
                    P::ViewModeration,
                    P::ViewPlayback,
                    P::ViewInternalEntries,
                    P::ViewUnpublishedStartlist,
                ],
            ),
            (
                Role::MusicCheck,
                vec![P::ViewPlayback, P::ViewUnpublishedStartlist, P::CheckSongs],
            ),
            (
                Role::Photographer,
                vec![
                    P::ViewModeration,
                    P::ViewPlayback,
                    P::ViewInternalEntries,
                    P::ViewUnpublishedStartlist,
                    P::ManageActPhotos,
                    P::HidePhotos,
                ],
            ),
            (
                Role::Support,
                vec![
                    P::ManageRegistrations,
                    P::ViewBirthdates,
                    P::ViewClubs,
                    P::ViewClubContacts,
                    P::ViewRiders,
                ],
            ),
        ];
        for (role, expected) in table {
            assert_eq!(permissions_of(&[role]), expected, "{role:?}");
        }
    }

    #[test]
    fn the_system_admin_has_every_permission_the_organizer_all_but_system_ones() {
        assert_eq!(Role::SystemAdmin.permissions(), Permission::ALL);
        let organizer: Vec<_> = Permission::ALL
            .iter()
            .copied()
            .filter(|p| !Permission::SYSTEM_ONLY.contains(p))
            .collect();
        assert_eq!(Role::Organizer.permissions(), organizer);
        for role in [Role::Support, Role::JuryLead, Role::Photographer] {
            assert!(!role.permissions().contains(&P::ManageSystem));
        }
    }

    #[test]
    fn only_organizers_manage_users_planning_and_the_competition() {
        let roles = [
            Role::Organizer,
            Role::SystemAdmin,
            Role::Support,
            Role::JuryLead,
            Role::Treasurer,
            Role::CheckIn,
            Role::MusicControl,
            Role::Moderation,
            Role::MusicCheck,
            Role::Photographer,
        ];
        for role in roles {
            let admin_only = [P::ManageUsers, P::PlanCompetition, P::ManageCompetition];
            for permission in admin_only {
                assert_eq!(
                    role.permissions().contains(&permission),
                    matches!(role, Role::Organizer | Role::SystemAdmin),
                    "{role:?} {permission:?}"
                );
            }
        }
    }

    #[test]
    fn backups_are_for_the_system_admin_only() {
        assert!(Permission::SYSTEM_ONLY.contains(&P::ManageBackups));
        assert!(!Role::Organizer.permissions().contains(&P::ManageBackups));
        assert!(Role::SystemAdmin.permissions().contains(&P::ManageBackups));
    }

    #[test]
    fn organizers_the_jury_lead_and_the_treasurer_mail_clubs() {
        let roles = [
            (Role::Organizer, true),
            (Role::SystemAdmin, true),
            (Role::JuryLead, true),
            (Role::Treasurer, true),
            (Role::CheckIn, false),
            (Role::MusicControl, false),
            (Role::Moderation, false),
            (Role::MusicCheck, false),
            (Role::Photographer, false),
            (Role::Support, false),
        ];
        for (role, mails) in roles {
            assert_eq!(
                role.permissions().contains(&P::MailClubs),
                mails,
                "{role:?}"
            );
        }
    }

    #[test]
    fn several_roles_grant_each_permission_once() {
        assert_eq!(
            permissions_of(&[Role::Moderation, Role::MusicControl]),
            [
                P::CheckIn,
                P::ControlMusic,
                P::ViewModeration,
                P::ViewPlayback,
                P::ViewInternalEntries,
                P::ViewUnpublishedStartlist,
                P::ManageActPhotos,
                P::HidePhotos
            ]
        );
    }

    #[test]
    fn organizers_music_control_and_the_photographer_manage_act_photos() {
        let roles = [
            (Role::Organizer, true),
            (Role::SystemAdmin, true),
            (Role::MusicControl, true),
            (Role::Photographer, true),
            (Role::Support, false),
            (Role::JuryLead, false),
            (Role::Treasurer, false),
            (Role::CheckIn, false),
            (Role::Moderation, false),
            (Role::MusicCheck, false),
        ];
        for (role, manages) in roles {
            assert_eq!(
                role.permissions().contains(&P::ManageActPhotos),
                manages,
                "{role:?}"
            );
        }
    }

    #[test]
    fn organizers_music_control_and_the_photographer_hide_photos() {
        let roles = [
            (Role::Organizer, true),
            (Role::SystemAdmin, true),
            (Role::MusicControl, true),
            (Role::Photographer, true),
            (Role::Support, false),
            (Role::JuryLead, false),
            (Role::Treasurer, false),
            (Role::CheckIn, false),
            (Role::Moderation, false),
            (Role::MusicCheck, false),
        ];
        for (role, hides) in roles {
            assert_eq!(
                role.permissions().contains(&P::HidePhotos),
                hides,
                "{role:?}"
            );
        }
    }

    #[test]
    fn the_photographer_writes_nothing_but_act_photos() {
        let writes = [
            P::ManageUsers,
            P::ManageBackups,
            P::PlanCompetition,
            P::ManageCompetition,
            P::ManageRegistrations,
            P::ManagePayments,
            P::ManageJury,
            P::ManageResults,
            P::CheckIn,
            P::ControlMusic,
            P::CheckSongs,
            P::MailClubs,
        ];
        for permission in writes {
            assert!(
                !Role::Photographer.permissions().contains(&permission),
                "{permission:?}"
            );
        }
    }
}
