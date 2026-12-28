use utoipa_axum::{router::OpenApiRouter, routes};

mod check_db_backup;
mod export_competition;
mod get_act;
mod get_act_song_download;
mod get_club;
mod get_club_mail_options;
mod get_competition_images;
mod get_competition_settings;
mod get_federation_representatives;
mod get_kuerfoto_image;
mod get_photos;
mod get_playback;
mod get_rider_delete_impact;
mod get_shown_kuerfotos;
pub(crate) mod get_song;
mod get_startlist_csv;
mod get_structure;
mod get_system_settings;
mod get_system_status;
mod get_video_application;
mod get_video_application_media;
mod get_video_application_pdf;
mod get_video_playback;
pub mod get_video_qualification_settings;
mod get_video_url_hint;
mod juryplan;
mod list_act_videos;
mod list_acts;
mod list_booking_log;
mod list_bookings;
mod list_categories;
mod list_check_ins;
mod list_club_acts;
mod list_club_groups;
mod list_club_judges;
mod list_club_mails;
mod list_club_pair_requests;
mod list_club_ride_conflicts;
mod list_club_riders;
mod list_clubs;
mod list_db_backups;
mod list_displays;
mod list_finals;
mod list_groups;
mod list_heats;
mod list_judges;
mod list_jury_plan;
mod list_jury_units;
mod list_kuerfotos;
mod list_missing_songs;
mod list_nextcloud_folders;
mod list_pair_requests;
mod list_photo_folders;
mod list_photos;
mod list_riders;
mod list_sponsors;
mod list_timeplan;
mod list_users;
mod list_video_applications;
mod list_work_queues;
pub(crate) mod predict_timeplan;
mod startlist;
mod timeplan_flow;
mod whoami;

pub fn get_query_router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(get_kuerfoto_image::get_kuerfoto_image))
        .routes(routes!(list_kuerfotos::list_kuerfotos))
        .routes(routes!(list_nextcloud_folders::list_nextcloud_folders))
        .routes(routes!(list_photo_folders::list_photo_folders))
        .routes(routes!(get_shown_kuerfotos::get_shown_kuerfotos))
        .routes(routes!(list_photos::list_photos))
        .routes(routes!(get_act::get_act))
        .routes(routes!(get_song::get_song))
        .routes(routes!(get_act_song_download::get_act_song_download))
        .routes(routes!(get_club::get_club))
        .routes(routes!(get_competition_images::get_competition_images))
        .routes(routes!(get_competition_settings::get_competition_settings))
        .routes(routes!(
            get_video_qualification_settings::get_video_qualification_settings
        ))
        .routes(routes!(
            get_federation_representatives::get_federation_representatives
        ))
        .routes(routes!(get_video_application::get_video_application))
        .routes(routes!(
            get_video_application_pdf::get_video_application_pdf
        ))
        .routes(routes!(
            get_video_application_media::get_video_application_media
        ))
        .routes(routes!(get_video_url_hint::get_video_url_hint))
        .routes(routes!(list_act_videos::list_act_videos))
        .routes(routes!(list_video_applications::list_video_applications))
        .routes(routes!(list_sponsors::list_sponsors))
        .routes(routes!(list_displays::list_displays))
        .routes(routes!(export_competition::export_competition))
        .routes(routes!(get_photos::get_photos))
        .routes(routes!(get_playback::get_playback))
        .routes(routes!(get_video_playback::get_video_playback))
        .routes(routes!(get_rider_delete_impact::get_rider_delete_impact))
        .routes(routes!(list_club_riders::list_club_riders))
        .routes(routes!(list_club_pair_requests::list_club_pair_requests))
        .routes(routes!(list_jury_units::list_jury_units))
        .routes(routes!(list_users::list_users))
        .routes(routes!(list_db_backups::list_db_backups))
        .routes(routes!(check_db_backup::check_db_backup))
        .routes(routes!(list_missing_songs::list_missing_songs))
        .routes(routes!(whoami::whoami))
        .routes(routes!(get_system_status::get_system_status))
        .routes(routes!(get_system_settings::get_system_settings))
        .routes(routes!(list_work_queues::list_work_queues))
        .routes(routes!(list_riders::list_riders))
        .routes(routes!(list_pair_requests::list_pair_requests))
        .routes(routes!(list_club_acts::list_club_acts))
        .routes(routes!(list_acts::list_acts))
        .routes(routes!(list_categories::list_categories))
        .routes(routes!(list_finals::list_finals))
        .routes(routes!(list_heats::list_heats))
        .routes(routes!(list_timeplan::list_timeplan))
        .routes(routes!(startlist::startlist))
        .routes(routes!(get_startlist_csv::get_startlist_csv))
        .routes(routes!(get_structure::get_structure))
        .routes(routes!(predict_timeplan::predict_timeplan))
        .routes(routes!(timeplan_flow::timeplan_flow))
        .routes(routes!(list_clubs::list_clubs))
        .routes(routes!(list_bookings::list_bookings))
        .routes(routes!(list_booking_log::list_booking_log))
        .routes(routes!(list_groups::list_groups))
        .routes(routes!(list_club_groups::list_club_groups))
        .routes(routes!(list_check_ins::list_check_ins))
        .routes(routes!(list_club_judges::list_club_judges))
        .routes(routes!(list_club_ride_conflicts::list_club_ride_conflicts))
        .routes(routes!(list_judges::list_judges))
        .routes(routes!(list_jury_plan::list_jury_plan))
        .routes(routes!(juryplan::juryplan))
        .routes(routes!(list_club_mails::list_club_mails))
        .routes(routes!(get_club_mail_options::get_club_mail_options))
}
