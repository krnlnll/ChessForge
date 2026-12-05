pub mod app;
pub mod ads;
pub mod backup;
pub mod keeper;
pub mod lab;
pub mod labx;
pub mod bughouse;
pub mod book;
pub mod books;
pub mod boards;
pub mod campaign;
pub mod challenges;
pub mod chat;
pub mod clock;
pub mod coach;
pub mod core;
pub mod data;
pub mod detect;
pub mod engines;
pub mod guide;
pub mod lan;
pub mod lanswiss;
pub mod learn;
pub mod modkit;
pub mod mods;
pub mod profile;
pub mod profiles;
pub mod review;
pub mod llm;
pub mod mirror;
pub mod nightly;
pub mod rivalmem;
pub mod roundtable;
pub mod studio;
pub mod tournament;
pub mod training;

use tauri::Manager;

/// When the process started (startup time is measured from here).
pub static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

pub fn run() {
    STARTED.get_or_init(std::time::Instant::now);
    let builder = tauri::Builder::default().plugin(tauri_plugin_dialog::init()).plugin(tauri_plugin_opener::init());
    // Opt-in updates from the signed manifest in krnlnll/ChessReleases Releases (desktop; see update.ts).
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build()).plugin(tauri_plugin_process::init());
    builder
        .setup(|app| {
            // Portable mode: data beside the program when portable.txt is there.
            let portable = std::env::current_exe().ok().and_then(|e| e.parent().and_then(profiles::portable_data));
            let data = match portable {
                Some(d) => d,
                None => app.path().app_data_dir()?,
            };
            let user_mods = data.join("mods");
            // Bundled example mods, then the user's own mods folder.
            let mut mod_dirs = Vec::new();
            if let Ok(res) = app.path().resource_dir() {
                mod_dirs.push(res.join("mods"));
            }
            #[cfg(debug_assertions)]
            mod_dirs.push(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../mods"));
            mod_dirs.push(user_mods.clone());
            let inner = app::Inner::new(app::Paths { data, mod_dirs, user_mods }).map_err(|e| Box::<dyn std::error::Error>::from(e))?;
            let inner = std::sync::Arc::new(inner);
            coach::load_net(&inner);
            coach::start_scheduler(app.handle().clone(), inner.clone());
            keeper::start(app.handle().clone(), inner.clone());
            lab::load(&inner);
            // Syzygy tables from the folder the user chose (never bundled).
            if let Some(path) = app::lock(&inner.db).get("syzygyPath").filter(|p| !p.trim().is_empty()) {
                if let Err(e) = engines::forgemax::syzygy::set_path(&path) {
                    eprintln!("endgame tables: {}", e);
                }
            }
            app.manage(app::AppState(inner));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app::get_catalog,
            lab::lab_get,
            lab::lab_set,
            lab::lab_bench,
            lab::lab_autotune,
            lab::lab_texel,
            lab::lab_texel_apply,
            labx::lab_jobs,
            labx::lab_job_cancel,
            labx::lab_jobs_clear,
            labx::lab_sprt,
            labx::lab_league,
            labx::lab_spsa,
            labx::lab_epd_run,
            labx::lab_epd_check,
            labx::lab_disagree,
            labx::lab_blunders,
            labx::lab_tree,
            labx::lab_tt,
            labx::lab_profile_run,
            labx::lab_eval_split,
            labx::lab_history,
            labx::lab_history_add,
            labx::mind_timeline,
            labx::mind_timeline_add,
            labx::mind_timeline_clear,
            labx::mind_net,
            labx::lab_history_delete,
            labx::lab_save_text,
            labx::lab_suites,
            labx::lab_suite_save,
            labx::lab_suite_delete,
            labx::lab_suite_from_found,
            labx::books_list,
            labx::books_lines,
            labx::books_create,
            labx::books_rename,
            labx::books_delete,
            labx::books_put_lines,
            labx::books_import_pgn,
            labx::books_active,
            labx::books_set_active,
            labx::lab_profiles,
            labx::lab_profile_save,
            labx::lab_profile_delete,
            labx::lab_profile_mod,
            studio::classics_list,
            studio::classics_open,
            studio::exam_start,
            studio::exam_move,
            studio::studio_balance,
            studio::studio_selfbook_clear,
            studio::studio_compare,
            studio::hoe_pick,
            studio::hoe_answer,
            studio::studio_clock_stats,
            studio::studio_plan,
            studio::studio_plan_mark,
            studio::perf_ready,
            studio::perf_now,
            challenges::challenges_list,
            challenges::challenge_used,
            coach::mirror_build,
            coach::mirror_get,
            coach::mirror_spec,
            coach::teach_start,
            coach::teach_move,
            coach::teach_cancel,
            coach::lessons_list,
            coach::lesson_delete,
            coach::rival_memory,
            coach::rival_hello,
            coach::nightly_get,
            coach::nightly_set,
            coach::nightly_run_now,
            coach::net_status,
            coach::net_train,
            coach::net_stop,
            coach::net_delete,
            coach::detect_engines,
            app::explore_view,
            app::puzzle_peek,
            keeper::auto_backup_get,
            keeper::auto_backup_set,
            keeper::auto_backup_now,
            keeper::sync_get,
            keeper::sync_set,
            keeper::sync_now,
            coach::comment_last,
            app::get_state,
            app::set_clock_running,
            app::time_presets,
            app::setup_of,
            app::setup_from_fen,
            app::setup_check,
            app::setup_start,
            app::review_game,
            app::cached_review,
            app::rematch,
            app::premove_targets,
            app::puzzles_scan,
            app::puzzles_list,
            app::puzzle_load,
            app::puzzle_attempt,
            app::trainer_start,
            app::trainer_move,
            app::trainer_reply,
            app::trainer_known,
            app::explain_ply,
            app::endgame_start,
            app::endgame_hint,
            app::leaderboard,
            app::piece_preview,
            app::board_validate,
            app::mod_save,
            app::mod_export,
            app::mod_import,
            app::read_svg,
            app::pgn_read,
            app::pgn_open,
            app::pgn_import_db,
            app::games_search,
            app::stored_open,
            app::opening_info,
            app::book_list,
            app::book_save,
            app::book_reset,
            boards::boards_list,
            app::tournament_max_concurrency,
            app::tournament_god,
            guide::developer_guide,
            ads::ads_list,
            app::bug_host,
            app::bug_join,
            app::bug_move,
            app::bug_resign,
            app::bug_leave,
            app::bug_state,
            app::brain_set,
            guide::developer_guide_save,
            app::tournament_god_state,
            boards::board_add,
            boards::board_open,
            boards::board_close,
            app::game_frames,
            app::save_bytes,
            app::backup_create,
            app::backup_restore,
            app::welcome_info,
            app::continue_last,
            app::roundtable_council,
            app::roundtable_stop,
            app::profile_rating,
            app::profile_weakness,
            app::profile_analyze,
            app::campaign_list,
            app::campaign_start,
            app::annotate,
            app::profiles_list,
            app::profile_create,
            app::profile_switch,
            app::profile_delete,
            app::stats_visual,
            app::corr_export,
            app::corr_import,
            app::daily_status,
            app::srs_due_list,
            app::srs_opening_load,
            app::srs_opening_attempt,
            app::guess_start,
            app::guess_move,
            app::calc_start,
            app::calc_answer,
            app::set_veil,
            app::rep_add,
            app::rep_here,
            app::rep_delete,
            app::chat_list,
            app::chat_send,
            app::lan_status,
            app::lan_host,
            app::lan_join,
            app::lan_leave,
            app::lan_offer,
            app::lan_answer,
            app::lan_emote,
            lanswiss::swiss_lan_open,
            lanswiss::swiss_lan_pair,
            lanswiss::swiss_lan_result,
            lanswiss::swiss_lan_view,
            lanswiss::swiss_lan_close,
            lanswiss::swiss_lan_join,
            lanswiss::swiss_lan_report,
            lanswiss::swiss_lan_leave,
            app::lan_signal,
            app::new_game,
            app::set_seats,
            app::play_move,
            app::engine_move,
            app::stop_engine,
            app::goto_ply,
            app::resign,
            app::set_god_lock,
            app::analyze,
            app::export_pgn,
            app::save_engine,
            app::delete_engine,
            app::test_engine,
            app::get_stats,
            app::book_here,
            app::stored_game_pgn,
            app::tournament_start,
            app::tournament_status,
            app::tournament_stop,
            app::license_status,
            app::admin_logout,
            app::admin_login,
            app::admin_reset_learning,
            app::reload_mods,
            app::settings_get,
            app::settings_set,
            app::app_version,
        ])
        .run(tauri::generate_context!())
        .expect("error while running ChessForge");
}
