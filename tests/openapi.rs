//! Guards the OpenAPI document the frontend client is generated from.

use einrad_server::http_server::routes::get_api_openapi;
use utoipa::openapi::HttpMethod;

const COMMANDS: &[&str] = &[
    "add_category",
    "add_final",
    "add_heat",
    "add_rider",
    "add_sponsor",
    "add_timeplan_entry",
    "create_booking",
    "create_club",
    "create_competition",
    "create_club_group",
    "delete_booking",
    "delete_category",
    "delete_club_group",
    "delete_rider",
    "delete_final",
    "delete_heat",
    "delete_info_board_state",
    "delete_timeplan_entry",
    "edit_booking",
    "edit_category",
    "edit_competition",
    "edit_video_qualification_settings",
    "save_nextcloud_profile",
    "delete_nextcloud_profile",
    "test_nextcloud_profile",
    "save_info_board_state",
    "save_video_share_root",
    "delete_video_share_root",
    "test_video_share_root",
    "set_video_form_pdf",
    "save_federation_representative",
    "import_federation_representative_preset",
    "delete_federation_representative",
    "save_federation_representative_group",
    "delete_federation_representative_group",
    "save_video_application",
    "decide_video_application",
    "retry_video_download",
    "link_kuerfoto_from_source",
    "link_kuerfoto_url",
    "retry_kuerfoto",
    "unlink_kuerfoto",
    "delete_all_video_downloads",
    "delete_video_download",
    "delete_video_application_pdf",
    "edit_club_act",
    "edit_rider",
    "set_single",
    "request_pair",
    "link_pair",
    "leave_pair",
    "dissolve_pair",
    "edit_final",
    "edit_heat",
    "edit_timeplan_entry",
    "import_competition",
    "login",
    "logout",
    "move_category_down",
    "move_category_up",
    "move_timeplan_down",
    "move_timeplan_up",
    "preview_club_mail",
    "preview_competition_import",
    "register",
    "reload_db",
    "create_db_backup",
    "delete_db_backups",
    "delete_display",
    "pair_display",
    "poll_display",
    "rename_display",
    "request_pairing_code",
    "revoke_display",
    "renormalize_all_songs",
    "renormalize_song",
    "restore_db_backup",
    "clear_act_song",
    "remove_competition_logo",
    "rename_club",
    "rename_club_group",
    "replace_act_rider",
    "request_password_reset",
    "resend_mail_validation",
    "remove_rerun",
    "reset_block_order",
    "reset_password",
    "save_act_song",
    "schedule_rerun",
    "send_club_mail",
    "set_act_music_started",
    "set_video_playback",
    "set_act_order",
    "set_block_order",
    "combine_blocks",
    "set_block_warmup",
    "set_checked_in",
    "set_club_group_members",
    "set_club_group_type",
    "set_club_responsible",
    "set_competition_logo",
    "set_break_image",
    "set_image_source",
    "refresh_images",
    "remove_break_image",
    "remove_sponsor",
    "reorder_sponsors",
    "update_sponsor",
    "upload_sponsor_image",
    "set_final_placement",
    "create_award_groups",
    "save_award_group",
    "move_award_group",
    "delete_award_group",
    "set_award_place",
    "show_award",
    "set_fee_waived",
    "set_final_published",
    "set_heat_skip",
    "set_photo_hidden",
    "set_song_checked",
    "set_original_song",
    "set_user_roles",
    "set_official_video_form_url",
    "set_video_downloads",
    "set_video_size_limits",
    "set_ffmpeg_max_jobs",
    "set_act_format",
    "set_act_withdrawn",
    "timeplan_backward",
    "timeplan_forward",
    "verify_email",
    "edit_jury_unit",
    "edit_jury_session",
    "set_jury_sessions",
    "save_double_jury",
    "dissolve_double_jury",
    "move_judge_registrations",
    "resolve_unmapped_registration",
    "add_club_judge",
    "delete_club_judge",
    "edit_club_judge",
    "set_jury_deployments_override",
    "assign_judge",
    "seat_judge",
    "set_assignment_absent",
    "set_jury_plan_published",
    "set_start_numbers_sealed",
    "set_startlist_published",
    "substitute_reserve",
    "unassign_judge",
];

const QUERIES: &[&str] = &[
    "export_competition",
    "get_act",
    "get_club",
    "get_club_mail_options",
    "get_competition_images",
    "get_competition_settings",
    "get_video_qualification_settings",
    "get_federation_representatives",
    "get_video_application",
    "get_video_application_pdf",
    "get_video_application_media",
    "get_video_url_hint",
    "list_act_videos",
    "list_video_applications",
    "list_sponsors",
    "list_displays",
    "get_photos",
    "get_kuerfoto_image",
    "list_kuerfotos",
    "get_awards",
    "get_award_screen",
    "list_photos",
    "get_playback",
    "get_video_playback",
    "get_rider_delete_impact",
    "get_song",
    "get_act_song_download",
    "get_startlist_csv",
    "get_structure",
    "get_system_settings",
    "get_system_status",
    "list_acts",
    "list_booking_log",
    "list_bookings",
    "list_categories",
    "list_check_ins",
    "list_club_acts",
    "list_club_groups",
    "list_club_riders",
    "list_club_pair_requests",
    "list_clubs",
    "list_finals",
    "list_heats",
    "list_info_board_states",
    "list_groups",
    "list_riders",
    "list_pair_requests",
    "list_timeplan",
    "list_users",
    "list_work_queues",
    "list_db_backups",
    "check_db_backup",
    "list_missing_songs",
    "predict_timeplan",
    "startlist",
    "whoami",
    "list_jury_units",
    "list_club_judges",
    "list_club_ride_conflicts",
    "list_club_mails",
    "list_judges",
    "list_jury_plan",
    "juryplan",
];

#[test]
fn every_command_is_documented_as_post() {
    let openapi = get_api_openapi();
    for name in COMMANDS {
        let path = format!("/api/command/{name}");
        let item = openapi
            .paths
            .paths
            .get(&path)
            .unwrap_or_else(|| panic!("{path} missing from OpenAPI"));
        assert!(item.post.is_some(), "{path} is not a POST endpoint");
    }
}

#[test]
fn every_query_is_documented_as_get() {
    let openapi = get_api_openapi();
    for name in QUERIES {
        let path = format!("/api/query/{name}");
        let item = openapi
            .paths
            .paths
            .get(&path)
            .unwrap_or_else(|| panic!("{path} missing from OpenAPI"));
        assert!(item.get.is_some(), "{path} is not a GET endpoint");
    }
}

#[test]
fn openapi_contains_no_unexpected_paths() {
    let openapi = get_api_openapi();
    assert_eq!(openapi.paths.paths.len(), COMMANDS.len() + QUERIES.len());
}

#[test]
fn every_operation_has_tags_and_responses() {
    let openapi = get_api_openapi();
    for (path, item) in &openapi.paths.paths {
        for method in [HttpMethod::Get, HttpMethod::Post] {
            let operation = match method {
                HttpMethod::Get => item.get.as_ref(),
                _ => item.post.as_ref(),
            };
            if let Some(operation) = operation {
                assert!(
                    operation.tags.as_ref().is_some_and(|t| !t.is_empty()),
                    "{path} has no tags"
                );
                assert!(
                    !operation.responses.responses.is_empty(),
                    "{path} has no responses"
                );
            }
        }
    }
}

#[test]
fn every_route_is_called_by_an_integration_test() {
    let tests_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let sources: Vec<String> = std::fs::read_dir(&tests_dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "rs") && !path.ends_with("openapi.rs")
        })
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect();

    let untested: Vec<_> = get_api_openapi()
        .paths
        .paths
        .into_keys()
        .filter(|path| {
            // Match the path exactly, followed by a query string or closing quote.
            !sources.iter().any(|source| {
                source.contains(&format!("{path}\"")) || source.contains(&format!("{path}?"))
            })
        })
        .collect();
    assert!(untested.is_empty(), "routes without tests: {untested:#?}");
}
