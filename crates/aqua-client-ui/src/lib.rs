//! Aquamarine Tauri desktop shell.
//!
//! Entry point for the mobile / desktop Tauri app. Registers the
//! command handlers from [`commands`] and wraps the shared
//! [`state::AppState`] in a `Mutex` for cross-command access.

pub mod state;
pub mod applock;
pub mod stars;
#[cfg(desktop)]
pub mod single;
pub mod profile_links;
pub mod commands;
mod incoming_crypto;
#[cfg(any(target_os = "android", test))]
mod push_preview;
pub mod media;
pub mod activity;
pub mod web;
pub mod media_server;
pub mod personal;
#[cfg(target_os = "linux")]
mod launcher_icon_linux;
pub mod history;
pub mod history_sync;
mod history_delta;
mod large_files;
pub mod devtrust;
pub mod security;
pub mod backups;
pub mod gpu;
pub mod stickers;
pub mod multidev;
#[cfg(any(target_os = "linux", target_os = "android"))]
#[allow(dead_code)] // gated development module, not registered in invoke handler
mod rtc_scope;
#[cfg(any(target_os = "linux", target_os = "android"))]
#[allow(dead_code)]
mod rtc2;
mod rtc2_product;
#[cfg(any(target_os="android",test))]
mod rtc_choice;
pub mod autodelete;
pub mod windows;
pub mod bluetooth;
pub mod servers;
pub mod mesh;
pub mod devlists;
pub mod relay_host;
pub mod push;
pub mod gallery;
pub mod accounts;
pub mod fsx;
pub mod vault_key;
pub mod ice;
#[cfg(any(target_os = "linux", target_os = "android"))]
mod rtc2_ice;
pub mod updates;
pub mod storage;
pub mod tray;
pub mod bgnotify;
pub mod crashreport;
pub mod music;
pub mod nsfw;
pub mod stt;
pub mod tinyasr;

use anyhow::Result;
use tauri::Manager;

/// Android / iOS entry point (desktop starts from `main.rs`).
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn mobile_main() {
    if let Err(e) = run() {
        eprintln!("aquamarine: {e:?}");
    }
}

pub fn run() -> Result<()> {
    // Before any thread or webview exists: the web process inherits it.
    #[cfg(target_os = "linux")]
    media_server::prefer_software_video_decoding();
    let _ = gpu::init();
    let builder = tauri::Builder::default();
    // Android: the Bluetooth sockets of nearby delivery live in Kotlin.
    #[cfg(target_os = "android")]
    let builder = builder.plugin(mesh::android_plugin()).plugin(relay_host::android::plugin()).plugin(gallery::android::plugin()).plugin(gallery::android::files_plugin()).plugin(updates::android::plugin());
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_biometric::init());
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None));
    // WebKitGTK denies camera / mic / screen capture unless the app answers
    // its permission request ("Mic test failed: NotAllowedError" on Linux).
    // The webview only ever shows our own UI, so grant what calls need.
    // Windows too: WebView2 asks "tauri.localhost wants to use your
    // microphone" and remembers a "Block" — with no way to ask again.
    #[cfg(any(target_os = "linux", windows))]
    let builder = builder.on_permission_request(|_, kind| {
        use tauri::webview::{PermissionKind as K, PermissionResponse as R};
        match kind {
            K::Microphone | K::Camera | K::DisplayCapture | K::Notifications | K::ClipboardRead => R::Allow,
            _ => R::Default,
        }
    });
    builder
        // Info by default (the plugin's default is Trace: every WebSocket
        // read and keyring call). AQUA_LOG=debug|trace for more.
        .plugin(
            tauri_plugin_log::Builder::default()
                .level(match std::env::var("AQUA_LOG").as_deref() {
                    Ok("trace") => log::LevelFilter::Trace,
                    Ok("debug") => log::LevelFilter::Debug,
                    Ok("warn") => log::LevelFilter::Warn,
                    _ => log::LevelFilter::Info,
                })
                .build(),
        )
        .setup(|app| {
            // Crashes of this side go to the developer (crashreport.rs).
            crashreport::install(app.handle());
            // Priority: AQUA_DATA_DIR env var > OS app-data dir > temp dir.
            // The env var is how you run two independent clients on the
            // same machine (each with its own identity + vault): set
            // AQUA_DATA_DIR to a distinct path per launch.
            let base_dir = std::env::var_os("AQUA_DATA_DIR")
                .map(std::path::PathBuf::from)
                .or_else(|| app.path().app_data_dir().ok())
                .unwrap_or_else(|| std::env::temp_dir().join("aquamarine-dev"));
            // Already running on this data folder: show that window, quit.
            #[cfg(desktop)]
            if !single::claim(app.handle(), &base_dir) {
                std::process::exit(0);
            }
            // Windows: after an update the taskbar kept the old logo (icon cache).
            personal::refresh_shortcuts_after_update(app.handle());
            // Several accounts on this device: each has its own directory
            // (accounts.rs); the first one is the base directory itself.
            let data_dir = accounts::resolve(&base_dir);
            app.manage(accounts::Base(base_dir));
            tracing::info!(path = %data_dir.display(), "aquamarine data directory");
            // Cached media (web previews, article videos / music) is played
            // through the asset protocol — also when AQUA_DATA_DIR points
            // outside the default scope (test clients on another drive).
            let _ = app.asset_protocol_scope().allow_directory(&data_dir, true);
            // Stickers / GIFs are shared by every account on this device.
            let shared = crate::accounts::shared_root(&data_dir);
            let _ = app.asset_protocol_scope().allow_directory(shared.join("stickers"), true);
            let _ = app.asset_protocol_scope().allow_directory(shared.join("gifs"), true);
            let _ = app.asset_protocol_scope().allow_directory(crate::storage::downloads_dir(&data_dir), true);
            let state = match state::AppState::boot(data_dir.clone()) {
                Ok(s) => s,
                // The key of this account's data can't be had: nothing else
                // is started, the window shows the recovery screen.
                Err(e) if e.downcast_ref::<vault_key::Locked>().is_some() => {
                    vault_key::enter_recovery(app, data_dir, format!("{e:#}"));
                    return Ok(());
                }
                Err(e) => return Err(e.into()),
            };
            // A passcode in the vault: start locked (applock.rs).
            if let Ok(s) = state.lock().or_else(|e| Ok::<_, ()>(e.into_inner())) {
                applock::init(&s);
                #[cfg(target_os = "android")]
                bgnotify::load_prefs(&s);
            }
            app.manage(state);
            let handle = app.handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                if applock::is_locked() { bgnotify::hide_on_lock(&handle); }
                bgnotify::listen(handle);
            });
            // Write changed chat history to the encrypted vault every few seconds.
            {
                let handle = app.handle().clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    let st = handle.state::<std::sync::Mutex<state::AppState>>();
                    history::flush_unlocked(&st);
                });
            }
            commands::spawn_activity_watcher(app.handle().clone());
            autodelete::spawn(app.handle().clone());
            rtc2_product::start(app.handle().clone());
            // Nearby delivery (Bluetooth, like Briar): listen for contacts.
            {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move { mesh::start(handle).await });
            }
            #[cfg(target_os = "linux")]
            linux_webview::configure(app);
            #[cfg(windows)]
            if let Some(win) = app.get_webview_window("main") {
                win_webview::allow_media(&win);
            }
            Ok(())
        })
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        // Closing the window with the tray icon on only hides it (Telegram-like).
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                if w.label() == "main" && tray::keeps_running() {
                    api.prevent_close();
                    let _ = w.hide();
                }
            }
        })
        .invoke_handler({
            // While the app is locked (a passcode, applock.rs) its commands
            // answer "locked": a webview without the lock screen gets nothing.
            let inner: Box<dyn Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync> = Box::new(tauri::generate_handler![
            vault_key::vault_boot_state,
            vault_key::vault_unlock_phrase,
            vault_key::vault_set_aside,
            applock::applock_state,
            applock::applock_set,
            applock::applock_options,
            applock::applock_clear,
            applock::applock_lock,
            applock::applock_unlock,
            applock::applock_unlock_bio,
            applock::applock_forgot_send,
            applock::applock_forgot_check,
            stars::star_verify,
            stars::my_star,
            stars::marks_live,
            ice::relay_ice,
            crashreport::report_error,
            crashreport::report_config,
            bgnotify::notify_front,
            commands::translate_text,
            music::music_status,
            music::music_set_own,
            music::music_clear_own,
            music::music_api,
            music::music_url,
            music::music_save,
            music::plugin_fetch,
            #[cfg(target_os = "linux")]
            commands::copy_png_linux,
            #[cfg(target_os = "linux")]
            commands::copy_text_linux,
            commands::picked_preview,
            commands::meet_qr,
            commands::meet_accept,
            bgnotify::notify_prefs,
            bgnotify::notify_message,
            bgnotify::notify_call,
            bgnotify::notify_permission,
            mesh::mesh_status,
            mesh::mesh_set_enabled,
            mesh::mesh_sync_now,
            #[cfg(target_os = "android")]
            mesh::mesh_prepare_bluetooth,
            bluetooth::bt_status,
            bluetooth::bt_devices,
            bluetooth::bt_power,
            bluetooth::bt_send,
            bluetooth::bt_answer,
            bluetooth::bt_receive,
            bluetooth::bt_show_inbox,
            bluetooth::bt_system_wizard,
            web::link_preview,
            commands::upload_attachment,
            commands::prepare_banner_video,
            gpu::gpu_status,
            stickers::create_sticker_pack,
            stickers::list_owned_sticker_packs,
            stickers::publish_owned_sticker_pack,
            stickers::unpublish_owned_sticker_pack,
            stickers::pack_add_files,
            stickers::pack_set_order,
            stickers::pack_set_icon,
            stickers::sticker_set_emoji,
            stickers::sticker_delete,
            stickers::sync_telegram_pack,
            stickers::check_pack_updates,
            stickers::pack_preview,
            media_server::transcode_media,
            gpu::set_gpu_mode,
            gpu::set_dmabuf,
            gpu::confirm_dmabuf,
            gpu::restart_app,
            commands::fetch_attachment,
            commands::restore_story_file,
            nsfw::nsfw_check,
            tinyasr::tinyasr_status,
            tinyasr::tinyasr_cancel,
            tinyasr::tinyasr_transcribe,
            stt::stt_status,
            stt::stt_download,
            stt::stt_delete,
            stt::stt_transcribe,
            stt::server_processing,
            commands::allow_media_preview,
            media_server::media_stream_url,
            media_server::probe_media,
            media_server::media_support,
            personal::save_sound,
            personal::list_sounds,
            personal::delete_sound,
            personal::write_theme_file,
            personal::read_theme_file,
            personal::save_console_bot,
            personal::save_temp_file,
            personal::temp_append,
            personal::set_window_icon,
            personal::set_shortcut_icon,
            personal::apply_launcher_icon,
            personal::save_wallpaper,
            personal::games_search,
            personal::game_icon,
            personal::game_cover,
            personal::load_keybindings,
            personal::save_keybindings,
            personal::open_keybindings_file,
            personal::list_wallpapers,
            personal::delete_wallpaper,
            commands::fed_peers,
            gallery::gallery_recent,
            gallery::gallery_ask,
            gallery::gallery_albums,
            gallery::file_pick_volumes,
            gallery::file_pick_from,
            servers::server_ping,
            servers::public_servers,
            profile_links::take_profile_link,
            accounts::accounts_list,
            accounts::account_switch,
            accounts::account_boot,
            accounts::account_forget,
            accounts::app_relaunch,
            history::history_flush,
            updates::update_check,
            updates::update_download,
            updates::update_install,
            servers::probe_servers,
            servers::scan_lan_relays,
            backups::backup_status,
            backups::backup_enable,
            backups::backup_phrase,
            backups::recovery_status,
            autodelete::get_chat_ttl,
            commands::bot_send_raw,
            commands::capsule_create,
            commands::capsules_mine,
            commands::capsule_stop,
            commands::capsule_open,
            multidev::handoff,
            multidev::sync_own,
            commands::group_control_admins,
            commands::forward_file,
            personal::write_text_file,
            windows::open_chat_window,
            windows::open_browser_window,
            commands::note_call,
            commands::webapp_init,
            commands::webapp_menu,
            commands::bot_commands,
            autodelete::set_chat_ttl,
            backups::recovery_create,
            backups::password_reset,
            backups::backup_now,
            backups::backup_disable,
            backups::backup_restore,
            web::cache_remote_media,
            web::telegraph_page,
            web::open_external,
            web::show_in_folder,
            commands::init_app,
            commands::complete_registration,
            commands::log_out,
            commands::list_chats,
            commands::get_messages,
            commands::get_messages_delta,
            commands::send_message,
            commands::verify_fingerprint,
            commands::session_fingerprint,
            commands::connect_to_server,
            commands::set_network_proxy,
            commands::request_email_code,
            commands::verify_email_code,
            commands::poll_email_code,
            commands::register_account,
            commands::signup_plain,
            commands::change_login_password,
            commands::signin_plain,
            commands::signin_telegram_only,
            commands::register_username,
            commands::search_directory,
            commands::group_search,
            commands::group_lookup,
            commands::group_name_set,
            commands::fetch_directory_profile,
            commands::publish_profile,
            commands::publish_profile_full,
            commands::set_profile_image,
            commands::set_profile_image_bytes,
            commands::set_profile_media_file,
            commands::clear_profile_image,
            commands::set_photo_privacy,
            commands::group_control,
            commands::group_control_to,
            commands::set_local_prefs,
            commands::login_account,
            multidev::list_devices,
            devtrust::device_trust,
            devtrust::device_approve,
            devtrust::device_decline,
            security::security_get,
            security::support_feed,
            security::support_policy,
            security::support_decide,
            security::support_finish,
            security::security_set_lock,
            security::totp_setup,
            security::totp_enable,
            security::totp_disable,
            security::totp_backup,
            security::pass_create,
            security::tg_link,
            security::tg_unlink,
            commands::tg_login_start,
            commands::has_motion_clip,
            commands::bot_hand_over,
            devlists::devlist_resets,
            devlists::devlist_reset_seen,
            devlists::devlist_reset,
            devlists::devlist_status,
            commands::tg_login_poll,
            multidev::remove_device,
            multidev::rename_device,
            commands::delete_group_message_of,
            commands::message_keys,
            commands::profile_media_path,
            commands::add_media_files,
            commands::delete_media_item,
            commands::delete_sticker_pack,
            commands::delete_gif,
            commands::rename_sticker_pack,
            commands::set_activity_detection,
            commands::current_activity,
            commands::start_bot_chat,
            commands::create_bot,
            commands::list_bots,
            commands::delete_bot,
            commands::bot_spec,
            commands::bot_manager_list,
            commands::bot_manager_register,
            commands::bot_manager_token,
            commands::bot_manager_delete,
            commands::server_quota,
            commands::start_chat_with,
            commands::list_groups,
            commands::create_group,
            commands::update_group,
            commands::community_offer,
            commands::community_accept,
            commands::link_discussion,
            commands::leave_group,
            commands::group_set_my_tag,
            commands::group_request_join,
            commands::group_send,
            commands::set_group_room,
            commands::edit_message,
            commands::edit_channel_post,
            commands::delete_message,
            commands::delete_messages_local,
            commands::delete_chat,
            commands::mark_chat_read,
            commands::mark_visible_mentions,
            commands::mark_thread_mentions,
            commands::set_tz_offset,
            commands::change_username,
            commands::follow_peer_by_uid,
            commands::channel_dm_open,
            relay_host::widget_update,
            relay_host::pip_enter,
            relay_host::screen_secure,
            commands::once_burn,
            commands::attach_file,
            commands::send_edited_video,
            commands::attach_file_as,
            commands::attach_bytes,
            commands::download_file,
            commands::stream_file,
            commands::open_saved_file,
            storage::storage_get,
            storage::storage_set,
            storage::storage_stats,
            storage::storage_clear,
            storage::storage_trim,
            storage::storage_traffic,
            storage::export_chats,
            tray::tray_set,
            tray::badge_set,
            relay_host::bg_sync_set,
            push::push_unifiedpush_set,
            push::push_unifiedpush_state,
            relay_host::call_service_set,
            relay_host::battery_exempt,
            commands::send_call_signal,
            rtc2_product::rtc2_available,
            rtc2_product::rtc2_android_enabled,
            rtc2_product::rtc2_android_exchange,
            rtc2_product::rtc2_peer_known,
            rtc2_product::rtc2_android_choice,
            rtc2_product::rtc2_android_legacy_choice,
            rtc2_product::rtc2_action,
            commands::send_control,
            commands::send_sticker,
            commands::send_gif,
            commands::send_voice_message,
            commands::send_circle_video,
            commands::begin_circle_video_upload,
            commands::append_circle_video_upload_chunk,
            commands::cancel_circle_video_upload,
            commands::finish_circle_video_upload,
            commands::send_edited_image,
            commands::save_sticker,
            commands::import_telegram_stickers,
            commands::server_packs,
            commands::import_pack_via_server,
            commands::inspect_owned_pack_link,
            commands::import_owned_pack_link,
            commands::pack_file_path,
            commands::list_local_media,
            commands::list_sticker_pack_summaries,
            commands::read_media_bytes,
            commands::read_user_image,
            commands::read_user_font,
            commands::copy_file_to,
            commands::export_download,
            commands::picked_media_path,
        ]);
            move |invoke| {
                if vault_key::failed() && !vault_key::allowed(invoke.message.command()) {
                    invoke.resolver.reject("vault-locked");
                    return true;
                }
                if applock::is_locked() && !applock::allowed(invoke.message.command()) {
                    invoke.resolver.reject("locked");
                    return true;
                }
                inner(invoke)
            }
        })
        .build(tauri::generate_context!())
        .map(|app| {
            app.run(|handle, ev| {
                if let tauri::RunEvent::Exit = ev {
                    rtc2_product::stop(handle);
                    history::flush_app(handle);
                }
            })
        })
        .map_err(anyhow::Error::from)?;
    Ok(())
}

/// WebView2 asked "http://tauri.localhost wants to use your microphone",
/// and a "Block" there stayed saved for good: calls went silent and nothing
/// in the app could undo it. Our own windows (the app, popped-out chats —
/// not the built-in browser's `web-*` windows) get the microphone and
/// camera without asking: a saved decision is set back to "allow", and new
/// requests are allowed by the handler.
#[cfg(windows)]
pub mod win_webview {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2Profile4, ICoreWebView2_13, COREWEBVIEW2_PERMISSION_KIND, COREWEBVIEW2_PERMISSION_KIND_CAMERA,
        COREWEBVIEW2_PERMISSION_KIND_MICROPHONE, COREWEBVIEW2_PERMISSION_STATE_ALLOW,
    };
    use webview2_com::{PermissionRequestedEventHandler, SetPermissionStateCompletedHandler};
    use windows::core::Interface;

    pub fn allow_media(win: &tauri::WebviewWindow) {
        let res = win.with_webview(|wv| unsafe {
            let Ok(core) = wv.controller().CoreWebView2() else { return };
            // A "Block" saved in the profile: back to "allow" for our origin.
            if let Ok(profile) = core.cast::<ICoreWebView2_13>().and_then(|c| c.Profile()).and_then(|p| p.cast::<ICoreWebView2Profile4>()) {
                for origin in [windows::core::w!("http://tauri.localhost"), windows::core::w!("https://tauri.localhost")] {
                    for kind in [COREWEBVIEW2_PERMISSION_KIND_MICROPHONE, COREWEBVIEW2_PERMISSION_KIND_CAMERA] {
                        let done = SetPermissionStateCompletedHandler::create(Box::new(|_| Ok(())));
                        if let Err(e) = profile.SetPermissionState(kind, origin, COREWEBVIEW2_PERMISSION_STATE_ALLOW, &done) {
                            tracing::warn!("WebView2: can't reset a saved permission: {e}");
                        }
                    }
                }
            }
            let handler = PermissionRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                    args.PermissionKind(&mut kind)?;
                    if kind == COREWEBVIEW2_PERMISSION_KIND_MICROPHONE || kind == COREWEBVIEW2_PERMISSION_KIND_CAMERA {
                        args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)?;
                    }
                }
                Ok(())
            }));
            let mut token = 0i64;
            if let Err(e) = core.add_PermissionRequested(&handler, &mut token) {
                tracing::warn!("WebView2: no permission handler: {e}");
            }
        });
        if let Err(e) = res {
            tracing::warn!("could not set up the WebView2 permissions: {e}");
        }
    }
}

/// WebKitGTK ships with WebRTC switched off; calls need it (plus media
/// streams for getUserMedia and MSE for in-app media playback).
#[cfg(target_os = "linux")]
pub mod linux_webview {
    use tauri::Manager;

    pub fn configure(app: &tauri::App) {
        let Some(win) = app.get_webview_window("main") else { return };
        configure_window(&win);
    }

    /// WebKitGTK settings every window of ours needs (calls, media, logs).
    pub fn configure_window(win: &tauri::WebviewWindow) {
        let res = win.with_webview(|wv| {
            use webkit2gtk::{SettingsExt, WebViewExt};
            let view = wv.inner();
            if let Some(s) = WebViewExt::settings(&view) {
                s.set_enable_webrtc(true);
                s.set_enable_media_stream(true);
                s.set_enable_mediasource(true);
                s.set_media_playback_requires_user_gesture(false);
                // JS console → stdout, so tools/aquamarine.sh's log has it.
                s.set_enable_write_console_messages_to_stdout(true);
                // No usable GPU (see gpu.rs): paint on the CPU directly
                // instead of compositing through emulated OpenGL.
                if crate::gpu::gpu_status().software {
                    s.set_hardware_acceleration_policy(webkit2gtk::HardwareAccelerationPolicy::Never);
                }
            }
        });
        if let Err(e) = res {
            tracing::warn!("could not configure the WebKitGTK webview: {e}");
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod glib_backport_tests {
    use gtk::glib::Variant;

    #[test]
    fn variant_string_iter_handles_all_affected_operations() {
        let v = Variant::array_from_iter::<String>(
            ["zero", "one", "two", "three", "four", "five"]
                .into_iter().map(Variant::from),
        );
        let mut it = v.array_iter_str().unwrap();
        assert_eq!(it.next(), Some("zero"));
        assert_eq!(it.nth(1), Some("two"));
        assert_eq!(it.next_back(), Some("five"));
        assert_eq!(it.nth_back(1), Some("three"));
        assert_eq!(it.next(), None);
        assert_eq!(v.array_iter_str().unwrap().last(), Some("five"));
    }
}
