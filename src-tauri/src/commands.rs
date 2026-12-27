//! Tauri commands invoked from the Vue frontend (see `src/lib/ipc.ts`).

use std::collections::HashMap;
use std::sync::Arc;

use tauri::{Manager, State};

use crate::ams::{NowPlaying, RemoteCommand};
use crate::ble::{BleHandle, Command};
use crate::groups::send::ToGroup;
use crate::map::calls::CallRecord;
use crate::messages::{Contact, StoredMessage};
use crate::pc_audio::{PcAudio, PcAudioStatus};
use crate::state::{DeviceStatus, Shared, Stamped};
use crate::store::StoredNotification;
use crate::tugboat::session::Skipped;
use crate::tugboat::{TugboatService, TugboatStatus};
use serde::Serialize;

pub struct AppState {
    pub shared: Arc<Shared>,
    pub ble: BleHandle,
    pub tugboat: TugboatService,
    pub devtools: Arc<crate::devtools::DevTools>,
    pub phone: Arc<crate::phone_link::PhoneLink>,
    pub air_pair: Arc<crate::phone_link::air_pair::AirPair>,
    pub pc_audio: Arc<PcAudio>,
    pub backup: crate::backup::BackupService,
}

type Result<T> = std::result::Result<T, String>;

/// Clear history and Remove imported history while a backup is being read or brought in.
const BACKUP_BUSY: &str =
    "Pickup is still bringing in your iPhone backup. Wait for it to finish, or cancel it, then try again.";

#[tauri::command]
pub fn get_status(state: State<'_, AppState>) -> DeviceStatus {
    state.shared.status()
}

#[tauri::command]
pub fn get_now_playing(state: State<'_, AppState>) -> Stamped<NowPlaying> {
    state.shared.now_playing_stamped()
}

#[tauri::command]
pub fn list_notifications(
    state: State<'_, AppState>,
    before_id: Option<i64>,
    limit: u32,
) -> Result<Vec<StoredNotification>> {
    state
        .shared
        .store
        .recent(limit.min(500), before_id, state.shared.live_session().as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn search_notifications(state: State<'_, AppState>, query: String, limit: u32) -> Result<Vec<StoredNotification>> {
    state
        .shared
        .store
        .search(&query, limit.min(500), state.shared.live_session().as_deref())
        .map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    pub people: Vec<Contact>,
    pub messages: Vec<StoredMessage>,
    pub notifications: Vec<StoredNotification>,
}

/// One search across people, texts and notifications (universal search).
#[tauri::command]
pub fn search_all(state: State<'_, AppState>, query: String, limit: u32) -> Result<SearchResults> {
    let limit = limit.clamp(1, 200);
    let store = &state.shared.store;
    let live = state.shared.live_session();
    let has_text = !query.trim().is_empty();
    Ok(SearchResults {
        people: store.search_contacts(&query, limit).map_err(|e| e.to_string())?,
        messages: store.search_messages(&query, limit).map_err(|e| e.to_string())?,
        notifications: if has_text {
            store
                .search(&query, limit, live.as_deref())
                .map_err(|e| e.to_string())?
        } else {
            Vec::new()
        },
    })
}

/// Clear history's slow part: the database (one transaction over every notification and text,
/// years of them after an import) and the photos and videos brought in from an iPhone backup,
/// which go with their texts. Returns the notification-id floor (`Store::clear_history`).
fn clear_stored_history(store: &crate::store::Store, local_dir: &std::path::Path) -> rusqlite::Result<i64> {
    let floor = store.clear_history()?;
    crate::backup::files::remove_all(local_dir);
    Ok(floor)
}

/// Settings › Data & privacy › Clear history. Async, with the database and file work on a blocking
/// thread: a big history (or thousands of imported photos) must never freeze the window.
#[tauri::command]
pub async fn clear_history(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<()> {
    // An import still writing would put texts and photos back after the clear.
    if state.backup.busy() {
        return Err(BACKUP_BUSY.into());
    }
    let store = state.shared.store.clone();
    let dir = state.backup.local_dir().to_path_buf();
    let cleared_up_to = tauri::async_runtime::spawn_blocking(move || clear_stored_history(&store, &dir))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    // Pop-ups and the Bluetooth actor name notifications by row id, and those rows are gone: take
    // the pop-ups back (their buttons would act on nothing tug still shows) and have the actor drop
    // its map from the phone's notification ids to the cleared rows.
    crate::toast::withdraw_all(&app);
    state.ble.send(Command::ForgetRows { up_to: cleared_up_to });
    state.shared.group_lines.clear();
    crate::groups::tell(&state.shared, Vec::new());
    // The in-memory recent calls too (emits the empty list to the window).
    state.shared.set_calls(Vec::new());
    crate::bt_inventory::clear_last_report();
    Ok(())
}

#[tauri::command]
pub async fn perform_action(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    id: i64,
    positive: bool,
    // "Record" on a ringing call: answered, and recorded once its sound is on this PC.
    record: Option<bool>,
) -> Result<()> {
    let record = record == Some(true);
    let _ = (&app, &window, record);
    #[cfg(all(windows, debug_assertions))]
    if crate::calls::pretend::notification(&app, id).is_some() {
        crate::calls::pretend::rang(&app, positive, record);
        return Ok(());
    }
    // A ringing call is answered over the iPhone's phone line, when this PC has it.
    #[cfg(windows)]
    if let Ok(Some(n)) = state.shared.store.get(id, None) {
        let rings = n.category == "incomingCall";
        if rings
            && crate::calls::ring(&app, &window, n.uid, positive, record)
                .await
                .is_some()
        {
            return Ok(());
        }
    }
    state
        .ble
        .request(|reply| Command::PerformAction { id, positive, reply })
        .await
}

/// Call back on a missed call's notification, or on a call in the list that came through an app. The
/// owner's click in Pickup's window: see `return_call`.
#[tauri::command]
pub async fn call_back(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    id: Option<i64>,
    call: Option<CallRecord>,
) -> Result<crate::return_call::Done> {
    use tauri::Emitter;
    let _ = &window;
    // A missed call to the phone number: over the iPhone's phone line, when this PC has it.
    #[cfg(windows)]
    if let Some((number, done)) = id.and_then(|id| crate::return_call::by_number(&app, id)) {
        if let Some(said) = crate::calls::dial(&app, &window, Some(&number)).await {
            return said.map(|()| done);
        }
    }
    let pages = app.clone();
    let say = move |text: &str| {
        let _ = pages.emit_to("main", "call-back-doing", text);
    };
    match (id, call) {
        (Some(id), _) => crate::return_call::from_notification(&app, id, say).await,
        (_, Some(call)) => crate::return_call::from_call(&app, call, say).await,
        _ => Err("Nothing to call back".into()),
    }
}

#[tauri::command]
pub async fn media_command(state: State<'_, AppState>, command: String) -> Result<()> {
    let command = RemoteCommand::parse(&command).ok_or_else(|| format!("unknown media command {command}"))?;
    let requested_at = std::time::Instant::now();
    state
        .ble
        .request(|reply| Command::Media {
            command,
            requested_at,
            report_repeat: false,
            reply,
        })
        .await
}

#[tauri::command]
pub fn start_discovery(state: State<'_, AppState>) {
    state.ble.send(Command::StartDiscovery);
}

#[tauri::command]
pub fn stop_discovery(state: State<'_, AppState>) {
    state.ble.send(Command::StopDiscovery);
}

/// Re-run the iPhone inquiry (the find step calls this every ~15 s) so a phone made discoverable
/// after scanning began still appears, without disturbing the LE watcher or the rows already listed.
#[tauri::command]
pub fn rescan_discovery(state: State<'_, AppState>) {
    state.ble.send(Command::RescanDiscovery);
}

/// Unpair a leftover phone's LE and Classic bonds (both, matched by name), then keep scanning so it
/// reappears unpaired and ready to pair fresh.
#[tauri::command]
pub async fn remove_pairing(state: State<'_, AppState>, id: String) -> Result<()> {
    state.ble.request(|reply| Command::RemovePairing { id, reply }).await
}

#[tauri::command]
pub async fn pair_device(state: State<'_, AppState>, id: String) -> Result<()> {
    state.ble.request(|reply| Command::Pair { id, reply }).await
}

#[tauri::command]
pub fn confirm_pairing(state: State<'_, AppState>, accept: bool) {
    if let Some(tx) = state.shared.take_pairing_confirm() {
        let _ = tx.send(accept);
    }
}

#[tauri::command]
pub async fn use_device(state: State<'_, AppState>, id: String) -> Result<()> {
    state.ble.request(|reply| Command::UseDevice { id, reply }).await
}

#[tauri::command]
pub async fn forget_device(state: State<'_, AppState>) -> Result<()> {
    // Let go of the phone's audio before its pairing goes.
    state.pc_audio.forget().await;
    state.ble.request(|reply| Command::Forget { reply }).await
}

/// "Play iPhone audio on this PC": whether it's on, and why not when it couldn't be.
#[tauri::command]
pub fn pc_audio_status(state: State<'_, AppState>) -> PcAudioStatus {
    state.pc_audio.status()
}

/// "Play on this PC" (`on: true`) and "Stop". Turning on answers with Connecting at once; the
/// outcome arrives as a `pc-audio` event.
#[tauri::command]
pub fn pc_audio_set(state: State<'_, AppState>, on: bool) -> PcAudioStatus {
    state.pc_audio.set(on)
}

/// "Turn on automatically when my iPhone connects", for the phone tug uses now.
#[tauri::command]
pub fn pc_audio_set_auto(state: State<'_, AppState>, on: bool) -> Result<PcAudioStatus> {
    state.pc_audio.set_auto(on)
}

/// The iPhone started ringing: pause music and videos playing on this PC (`pc_media`). Answers how
/// many tug holds paused. The window decides when (Settings switch, `src/lib/callPause.ts`).
#[tauri::command]
pub async fn pc_media_pause() -> usize {
    crate::pc_media::pause().await
}

/// The call is over (or Resume was pressed): play again what tug paused and nobody changed since.
/// Answers how many played.
#[tauri::command]
pub async fn pc_media_resume() -> usize {
    crate::pc_media::resume().await
}

/// Resume was on offer long enough: let go of what tug paused, leaving it paused.
#[tauri::command]
pub async fn pc_media_release() {
    crate::pc_media::release().await
}

/// Pair the iPhone's Classic (texts) side from inside tug (setup's Texts step). The PIN shows in
/// tug via the pairing-request event, the same as notifications pairing.
#[tauri::command]
pub async fn pair_texts(state: State<'_, AppState>) -> Result<()> {
    state.ble.request(|reply| Command::PairTexts { reply }).await
}

#[tauri::command]
pub async fn set_advertising(state: State<'_, AppState>, enabled: bool) -> Result<()> {
    state
        .ble
        .request(|reply| Command::SetAdvertising { enabled, reply })
        .await
}

#[tauri::command]
pub fn list_messages(state: State<'_, AppState>, limit: u32) -> Result<Vec<StoredMessage>> {
    state
        .shared
        .store
        .recent_messages(limit.min(5000))
        .map_err(|e| e.to_string())
}

/// The newest text of every conversation, so ones older than the recent page still list.
#[tauri::command]
pub async fn conversation_heads(state: State<'_, AppState>, limit: u32) -> Result<Vec<StoredMessage>> {
    // A pass over the whole history (years of it, after an import): off the main thread.
    let store = state.shared.store.clone();
    tauri::async_runtime::spawn_blocking(move || store.conversation_heads(limit.min(5000)))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// One conversation's whole history (by its numbers), for opening it.
#[tauri::command]
pub async fn conversation_messages(state: State<'_, AppState>, addresses: Vec<String>) -> Result<Vec<StoredMessage>> {
    let store = state.shared.store.clone();
    tauri::async_runtime::spawn_blocking(move || store.conversation_messages(&addresses, 50_000))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// A stored photo's preview for its bubble (a JPEG data URI), or why there's none (a HEIC photo
/// without HEIF Image Extensions). By attachment id: the window never names a file.
#[tauri::command]
pub async fn attachment_preview(state: State<'_, AppState>, id: i64) -> Result<crate::backup::files::Preview> {
    let store = state.shared.store.clone();
    let dir = state.backup.local_dir().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        let Some((key, _)) = crate::backup::import::attachment_file(&store, id).map_err(|e| e.to_string())? else {
            return Ok(crate::backup::files::Preview::default());
        };
        Ok(crate::backup::files::preview(&dir, &key))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Open a stored photo or video in its default app (usually Photos).
#[tauri::command]
pub async fn open_attachment(state: State<'_, AppState>, id: i64) -> Result<()> {
    let store = state.shared.store.clone();
    let dir = state.backup.local_dir().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        let (key, _) = crate::backup::import::attachment_file(&store, id)
            .map_err(|e| e.to_string())?
            .ok_or("That photo isn't on this PC.")?;
        crate::backup::files::open(&dir, &key)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The iPhone backups on this PC (Apple Devices app or iTunes), newest first.
#[tauri::command]
pub async fn backup_list(state: State<'_, AppState>) -> Result<Vec<crate::backup::discover::BackupInfo>> {
    let backup = state.backup.clone();
    tauri::async_runtime::spawn_blocking(move || backup.list())
        .await
        .map_err(|e| e.to_string())
}

/// Windows' folder picker, for a backup kept somewhere else. `None` if nothing was picked; an
/// error if the folder isn't a backup.
#[tauri::command]
pub async fn backup_pick_folder(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<crate::backup::discover::BackupInfo>> {
    use tauri_plugin_dialog::DialogExt;
    let backup = state.backup.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(folder) = app
            .dialog()
            .file()
            .blocking_pick_folder()
            .and_then(|p| p.into_path().ok())
        else {
            return Ok(None);
        };
        backup.picked(&folder).map(Some).ok_or_else(|| {
            "That folder isn't an iPhone backup. Choose the folder named with a long string of letters and numbers."
                .to_string()
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn backup_status(state: State<'_, AppState>) -> crate::backup::BackupStatus {
    state.backup.status()
}

/// Unlock (an encrypted backup's `password` is used once, in memory, and never kept) and read a
/// backup. The outcome arrives as `backup-import` events.
#[tauri::command]
pub fn backup_open(state: State<'_, AppState>, id: String, password: Option<String>) -> Result<()> {
    state.backup.open(&id, password)
}

#[tauri::command]
pub fn backup_import(state: State<'_, AppState>, texts: bool, photos: bool) -> Result<()> {
    state.backup.import(texts, photos)
}

/// Cancel reading or importing, or close a backup that was read.
#[tauri::command]
pub fn backup_cancel(state: State<'_, AppState>) {
    state.backup.cancel();
}

/// What's in tug from a backup now (for Settings and the "From your iPhone backup" label).
#[tauri::command]
pub fn backup_imported(state: State<'_, AppState>) -> Result<crate::backup::import::Imported> {
    crate::backup::import::imported(&state.shared.store).map_err(|e| e.to_string())
}

/// Remove imported history: every text the import added and every photo it copied.
#[tauri::command]
pub async fn backup_remove_imported(state: State<'_, AppState>) -> Result<u64> {
    if state.backup.busy() {
        return Err(BACKUP_BUSY.into());
    }
    let store = state.shared.store.clone();
    let dir = state.backup.local_dir().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        let n = crate::backup::import::remove_imported(&store).map_err(|e| e.to_string())?;
        let keep = crate::backup::import::file_keys(&store).map_err(|e| e.to_string())?;
        let files = crate::backup::files::remove_unreferenced(&dir, &keep);
        log::info!("backup: removed imported history ({n} texts, {files} files)");
        Ok(n)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn get_contacts(state: State<'_, AppState>) -> Result<Vec<Contact>> {
    state.shared.store.contacts().map_err(|e| e.to_string())
}

/// Send a reply through the iPhone. Resolves with the stored message even when the phone didn't
/// take it (status failed, shown with Retry); an error means nothing was saved, so the composer
/// keeps the text. `answering` is the text it answers, if any: one that was written in a group is
/// never answered to its sender alone.
#[tauri::command]
pub async fn send_message(
    state: State<'_, AppState>,
    address: String,
    text: String,
    answering: Option<i64>,
) -> Result<StoredMessage> {
    if answering.is_some_and(|m| crate::groups::is_in_a_group(&state.shared.store, m)) {
        return Err(crate::groups::NOT_TO_ONE.into());
    }
    crate::map::service::send_text(&state.shared, &address, &text).await
}

#[tauri::command]
pub fn text_groups(state: State<'_, AppState>) -> Result<Vec<crate::groups::TextGroup>> {
    state.shared.store.text_groups().map_err(|e| e.to_string())
}

/// One group's whole history, for opening it.
#[tauri::command]
pub async fn group_messages(state: State<'_, AppState>, group: i64) -> Result<Vec<StoredMessage>> {
    let store = state.shared.store.clone();
    tauri::async_runtime::spawn_blocking(move || store.group_messages(group, 50_000))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// `set_conversation_hidden` for a group.
#[tauri::command]
pub fn set_group_hidden(state: State<'_, AppState>, group: i64, undo_at: Option<i64>) -> Result<i64> {
    let at = undo_at.unwrap_or_else(crate::state::now_ms);
    let hidden = undo_at.is_none();
    let counts = state.shared.store.set_group_hidden(group, at, hidden);
    log::info!("{}", counts.map_err(|e| e.to_string())?.log_line(hidden));
    Ok(at)
}

/// Give a group the name it has in Messages. Null when another one has it already: `together` makes
/// the two one, and the id is that one's then.
#[tauri::command]
pub fn name_text_group(state: State<'_, AppState>, group: i64, name: String, together: bool) -> Result<Option<i64>> {
    crate::groups::name(&state.shared, group, &name, together)
}

/// Which group's conversation the window shows. What its text waits for isn't also said on the desktop.
#[tauri::command]
pub fn reads_group(app: tauri::AppHandle, group: Option<i64>) {
    #[cfg(windows)]
    crate::desktop::reads_group(&app, group);
    #[cfg(not(windows))]
    let _ = (app, group);
}

/// Look on the phone's screen who writes in this group, and which of the texts Pickup has are its. How
/// many people are new.
#[tauri::command]
pub async fn read_text_group(app: tauri::AppHandle, group: i64) -> Result<usize> {
    crate::groups::send::read(&app, group).await
}

/// Answer a group, on the phone's screen: the owner's click on Send in Pickup's window.
#[tauri::command]
pub async fn send_to_group(app: tauri::AppHandle, group: i64, text: String) -> Result<ToGroup> {
    crate::groups::send::to_group(&app, group, &text, None).await
}

#[tauri::command]
pub async fn retry_to_group(app: tauri::AppHandle, id: i64) -> Result<ToGroup> {
    let state = app.state::<AppState>();
    let m = state.shared.store.message(id).map_err(|e| e.to_string())?;
    crate::groups::send::again(&app, m.ok_or("That text isn't in Pickup any more")?, None).await
}

/// "Don't send", under a text that waits for the phone to be unlocked.
#[tauri::command]
pub fn dont_send_to_group(id: i64) {
    crate::groups::send::dont(id);
}

/// Send a failed message again: the same message, to the same number.
#[tauri::command]
pub async fn retry_message(state: State<'_, AppState>, id: i64) -> Result<StoredMessage> {
    crate::map::service::retry_text(&state.shared, id).await
}

/// The phone's recent calls (PBAP call history), newest first.
#[tauri::command]
pub fn get_calls(state: State<'_, AppState>) -> Vec<CallRecord> {
    state.shared.calls()
}

/// Recent calls are on screen: pull them again soon (throttled in the service).
#[tauri::command]
pub fn refresh_calls(state: State<'_, AppState>) {
    if let Some(map) = state.shared.map.get() {
        map.refresh_calls(std::time::Duration::ZERO);
    }
}

/// Experimental: place a call on the iPhone over its hands-free link (see `hfp`). Without a
/// number it only checks that the link can be opened, which Settings does before Call
/// buttons are shown.
#[tauri::command]
pub async fn dial(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    number: Option<String>,
) -> Result<()> {
    let _ = (&app, &window);
    #[cfg(windows)]
    if let Some(done) = crate::calls::dial(&app, &window, number.as_deref()).await {
        return done;
    }
    let map = state.shared.map.get().cloned().ok_or("Message service isn't running")?;
    map.dial(number).await
}

/// The phone's apps that only come through when switched on, for Settings › Notifications.
#[tauri::command]
pub fn optional_apps(state: State<AppState>) -> Result<Vec<crate::state::AppName>> {
    let names = state.shared.store.app_names().map_err(|e| e.to_string())?;
    Ok(names
        .into_iter()
        .filter(|(app_id, _)| crate::allowed::optional(app_id))
        .map(|(app_id, app_name)| crate::state::AppName { app_id, app_name })
        .collect())
}

/// An app's real icon (data URI) for the Feed, fetched once from the App Store and cached.
/// Off when the user switched App icons off in Data & privacy.
#[tauri::command]
pub async fn app_icon(app: tauri::AppHandle, state: State<'_, AppState>, app_id: String) -> Result<Option<String>> {
    if state.shared.store.setting("ui.appIcons").ok().flatten().as_deref() == Some("false") {
        return Ok(None);
    }
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || crate::app_icons::icon(&dir, &app_id))
        .await
        .map_err(|e| e.to_string())?
}

/// The app's own website (from the same App Store lookup as its icon), for "Open" on apps tug
/// has no page for. Off with App icons, since it sends the app's ID the same way.
#[tauri::command]
pub async fn app_website(app: tauri::AppHandle, state: State<'_, AppState>, app_id: String) -> Result<Option<String>> {
    use tauri::Manager;
    if state.shared.store.setting("ui.appIcons").ok().flatten().as_deref() == Some("false") {
        return Ok(None);
    }
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || crate::app_icons::website(&dir, &app_id))
        .await
        .map_err(|e| e.to_string())?
}

/// The playing album's cover (data URI) for the Now Playing card:
/// from the cache, or looked up in Apple's public catalog by artist and album only (see
/// `album_art`). Nothing is looked up while Show album art is off.
#[tauri::command]
pub async fn album_art(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    artist: String,
    album: String,
) -> Result<Option<String>> {
    use tauri::Manager;
    let store = state.shared.store.clone();
    // Read now, and again after the lookup waits its turn: switching it off stops a waiting lookup.
    let enabled = move || {
        let setting = store.setting(crate::album_art::SETTING).ok().flatten();
        crate::album_art::enabled_from_setting(setting.as_deref())
    };
    if !enabled() {
        return Ok(None);
    }
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || crate::album_art::art(&dir, &artist, &album, &enabled))
        .await
        .map_err(|e| e.to_string())?
}

/// A contact's photo (data URI) for their avatar, when the iPhone shared one over PBAP. `key` is a
/// phone number or a name as the avatar shows it; the number is matched exactly, the name only when
/// one contact of that name has a photo. `None` falls the UI back to initials. Photos are local
/// only — nothing is sent anywhere — so, unlike app icons, there's no setting to gate this.
#[tauri::command]
pub async fn contact_photo(app: tauri::AppHandle, state: State<'_, AppState>, key: String) -> Result<Option<String>> {
    use tauri::Manager;
    let number = crate::map::address::normalize(&key);
    let hash = state
        .shared
        .store
        .contact_photo_key(Some(&number), Some(&key))
        .map_err(|e| e.to_string())?;
    let Some(hash) = hash else {
        return Ok(None);
    };
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || crate::contact_photos::photo_data_uri(&dir, &hash))
        .await
        .map_err(|e| e.to_string())
}

/// A switch is still off and the user may be flipping it (the switches on screen, or setup's
/// first minutes): check notifications and texts every couple of seconds. Contacts follow
/// `set_switches_visible` instead: they're a whole PBAP connection per check.
#[tauri::command]
pub fn set_watching(state: State<'_, AppState>, on: bool) {
    state.shared.set_watching(on);
}

/// The iPhone's switches are on screen (setup, Settings › iPhone), or stopped being: Sync Contacts
/// is checked every few seconds while they are, so flipping it either way shows. Renewed by the
/// window; lapses on its own.
#[tauri::command]
pub fn set_switches_visible(state: State<'_, AppState>, on: bool) {
    if let Some(map) = state.shared.map.get() {
        map.switches_on_screen(on);
    }
}

/// Check the iPhone's switches now: the user pressed "Check again". Sync Contacts is the one that
/// needs asking the phone; the others follow live.
#[tauri::command]
pub fn check_switches(state: State<'_, AppState>) {
    if let Some(map) = state.shared.map.get() {
        map.check_contacts();
    }
}

/// The user is writing a text: have message access open by the time they press Send.
#[tauri::command]
pub fn warm_texts(state: State<'_, AppState>) {
    if let Some(map) = state.shared.map.get() {
        map.warm();
    }
}

/// The user opened these messages in tug: mark them read on the phone too.
#[tauri::command]
pub fn mark_read(state: State<'_, AppState>, message_ids: Vec<i64>) {
    if let Some(map) = state.shared.map.get() {
        map.mark_read(message_ids);
    }
}

/// Delete a conversation from tug, all of it rather than the rows the window has loaded:
/// notifications from `senders` ((app id, title) pairs) and texts with `addresses`. Returns the
/// delete's timestamp; passing it back as `undo_at` undoes exactly that delete. Local only.
#[tauri::command]
pub fn set_conversation_hidden(
    state: State<'_, AppState>,
    senders: Vec<(String, String)>,
    addresses: Vec<String>,
    undo_at: Option<i64>,
) -> Result<i64> {
    let (at, hidden) = match undo_at {
        Some(at) => (at, false),
        None => (
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0),
            true,
        ),
    };
    let counts = state
        .shared
        .store
        .set_conversation_hidden(&senders, &addresses, at, hidden)
        .map_err(|e| e.to_string())?;
    // Counts only: no names, numbers or words.
    log::info!("{}", counts.log_line(hidden));
    Ok(at)
}

/// Open a page of Windows Settings (setup's "Open Bluetooth settings" and friends). Only
/// known pages: the webview never gets to launch arbitrary URIs.
#[tauri::command]
pub fn open_windows_settings(page: String) -> Result<()> {
    let uri = match page.as_str() {
        "bluetooth" => "ms-settings:bluetooth",
        // Pairing without a cable, on a network Windows calls Public.
        "network" => "ms-settings:network-status",
        "location" => "ms-settings:privacy-location",
        // Voice typing's fix-it for a blocked microphone.
        "microphone" => "ms-settings:privacy-microphone",
        // ...and for a PC with no speech language to listen in.
        "language" => "ms-settings:regionlanguage",
        // Settings › Calls: a Windows update that isn't installed by itself, and an app that's in the way.
        "optionalUpdates" => "ms-settings:windowsupdate-optionalupdates",
        "apps" => "ms-settings:appsfeatures",
        other => return Err(format!("unknown settings page: {other}")),
    };
    std::process::Command::new("explorer.exe")
        .arg(uri)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// True when `url` is a plain http(s) URL with a host: the only thing `open_url` will launch.
/// Pure (no I/O) so it can be unit-tested; see the tests at the bottom of this file. We parse
/// by hand rather than add a URL crate — the check only needs scheme + host and to refuse
/// anything that could be a non-web URI (`file:`, `javascript:`, `ms-settings:`) or carry shell
/// metacharacters to `explorer.exe`.
pub fn is_http_url(url: &str) -> bool {
    // Nothing weird that a shell or the OS could reinterpret.
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let rest = match url.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") => rest,
        _ => return false,
    };
    // Authority is up to the first path/query/fragment delimiter.
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    // Drop any userinfo (after the last '@') and port (after ':'); a host must remain.
    let host_port = authority.rsplit('@').next().unwrap_or("");
    let host = host_port.split(':').next().unwrap_or("");
    !host.is_empty()
}

/// Open an http(s) link in the default browser (the "Open in browser" action on a notification).
/// Validated first so the webview can't ask us to launch a `file:`/`javascript:`/settings URI;
/// uses the same shell launch as `open_windows_settings`.
#[tauri::command]
pub fn open_url(url: String) -> Result<()> {
    if !is_http_url(&url) {
        return Err(format!("refusing to open non-web URL: {url}"));
    }
    open_in_browser(&url)
}

/// Hand a web address to Windows to open in the default browser. Not `explorer.exe <url>`:
/// on the test PC that opened File Explorer for addresses with a query (`?q=…`).
#[cfg(windows)]
pub(crate) fn open_in_browser(url: &str) -> Result<()> {
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let file = HSTRING::from(url);
    // SAFETY: plain FFI call; every pointer argument outlives the call.
    let result = unsafe { ShellExecuteW(None, w!("open"), &file, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    // ShellExecute reports success as a value above 32.
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!("Windows couldn't open the link (code {})", result.0 as isize))
    }
}

#[cfg(not(windows))]
pub(crate) fn open_in_browser(_url: &str) -> Result<()> {
    Err("Opening links is only supported on Windows".into())
}

/// The carrier of each of the phone's lines, as far as its SIM says (Settings, for their names).
#[tauri::command]
pub fn phone_lines(
    bar: tauri::State<'_, std::sync::Arc<crate::phone_link::status::PhoneStatusBar>>,
) -> Vec<Option<String>> {
    let bar = bar.follow();
    let lines = bar.borrow().lines.iter().map(|l| l.carrier.clone()).collect();
    lines
}

/// Unread texts, for the tray tooltip and the taskbar dot.
#[tauri::command]
pub fn set_unread(app: tauri::AppHandle, count: u32) -> Result<()> {
    crate::tray::set_unread(&app, count).map_err(|e| e.to_string())
}

/// Pop up a phone notification with the actions the frontend found for it (reply, mark
/// read, copy code, call back, clear). The frontend has already decided it should show
/// (toasts on, not do-not-disturb, app not muted, within the rate limit).
#[tauri::command]
pub fn show_toast(app: tauri::AppHandle, spec: crate::toast::ToastSpec) {
    // The sign-in window is up with the same thing.
    if crate::sign_in::covers(spec.id, &spec.title, spec.code.as_deref()) {
        return;
    }
    // A ringing call has a window of its own, with the pop-up for when that can't open.
    #[cfg(windows)]
    let Some(spec) = crate::desktop::rings(&app, spec) else {
        return;
    };
    crate::toast::show(&app, spec);
}

/// tug's window came on screen (`on`) or went away: while it's on screen, check every 2 s whether
/// previews should be hidden (sharing or presenting). Returns the answer now, so the banner is
/// right the moment the window shows; changes come as `screen-share` events.
#[tauri::command]
pub fn screen_share_watch(on: bool) -> crate::share_privacy::ShareState {
    #[cfg(windows)]
    {
        crate::share_privacy::watch(on)
    }
    #[cfg(not(windows))]
    {
        let _ = on;
        crate::share_privacy::ShareState::default()
    }
}

/// Whether Focus mode is holding pop-ups right now, for the window at startup; changes come as
/// `focus-state` events.
#[tauri::command]
pub fn focus_state() -> crate::focus_mode::FocusState {
    crate::focus_mode::state()
}

/// Copy text to the clipboard. Sync on purpose: Tauri runs sync commands on the main
/// (STA) thread, which the WinRT clipboard requires.
#[tauri::command]
pub fn copy_text(text: String) -> Result<()> {
    crate::clipboard::set_text(&text)
}

/// Put a verification code on the clipboard, kept out of Win+V history and cloud sync, and take it
/// off again after 2 minutes if it's still there: code fill's auto-copy, and every manual Copy code
/// (a code chip, Ctrl+Shift+C; a pop-up's Copy code takes the same path in `toast`). Only a code's
/// shape (4–8 digits, as `findCode` gives) is accepted, so the webview can't put free text here.
/// Sync for the same STA reason as `copy_text`.
#[tauri::command]
pub fn copy_code(app: tauri::AppHandle, code: String) -> Result<()> {
    if !crate::code_fill::is_code(&code) {
        return Err("That isn't a verification code".into());
    }
    crate::clipboard::set_text_private(&code)?;
    log::info!("code copied (kept out of clipboard history)");
    crate::sign_in::copied(&app, &code);
    crate::code_fill::clear_later(code);
    Ok(())
}

/// What the sign-in window shows, asked by its page when it loads; changes come as `sign-in`
/// events.
#[tauri::command]
pub fn sign_in_showing() -> Option<crate::sign_in::SignIn> {
    crate::sign_in::showing()
}

/// Approve or Deny in the sign-in window, for a request Pickup answers on the phone's own screen.
/// Refused from any other window: only a click there may start it.
#[tauri::command]
pub async fn sign_in_answer(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    approve: bool,
    number: Option<String>,
) -> Result<crate::phone_link::duo::Answered> {
    if window.label() != crate::sign_in::LABEL {
        return Err("Only the sign-in window can do that.".into());
    }
    crate::sign_in::answer(&app, &state.phone, approve, number.as_deref()).await
}

#[tauri::command]
pub fn sign_in_dismiss(app: tauri::AppHandle) {
    crate::sign_in::dismiss(&app);
}

/// Taskbar quick actions waiting to be carried out (oldest first); taking them clears them, so
/// each click runs once. The UI calls this once it has loaded and on every `quick-action` nudge.
#[tauri::command]
pub fn take_quick_actions() -> Vec<crate::quick_actions::QuickAction> {
    crate::quick_actions::take()
}

/// The type-the-code shortcut's state, for Settings.
#[tauri::command]
pub fn code_hotkey_status() -> crate::code_fill::HotkeyStatus {
    crate::code_fill::status()
}

/// Turn the type-the-code shortcut on (as one of the offered shortcuts) or off. Says whether
/// another app already holds it. Off the main thread: it waits for the hotkey thread.
#[tauri::command]
pub async fn set_code_hotkey(enabled: bool, keys: String) -> Result<crate::code_fill::HotkeyStatus> {
    tauri::async_runtime::spawn_blocking(move || crate::code_fill::apply(enabled, &keys))
        .await
        .map_err(|e| e.to_string())
}

/// The quick text shortcut's state, for Settings.
#[tauri::command]
pub fn quick_text_hotkey_status() -> crate::code_fill::HotkeyStatus {
    crate::quick_text::status()
}

/// Turn the quick text shortcut on (as one of the offered shortcuts) or off. Says whether another
/// app already holds it. Off the main thread: it waits for the hotkey thread.
#[tauri::command]
pub async fn set_quick_text_hotkey(enabled: bool, keys: String) -> Result<crate::code_fill::HotkeyStatus> {
    tauri::async_runtime::spawn_blocking(move || crate::quick_text::apply(enabled, &keys))
        .await
        .map_err(|e| e.to_string())
}

/// The quick text composer closed. With `give_back` (sent, or cancelled), the app the shortcut
/// was pressed in gets the keyboard back and tug's window goes back to how it was; without, tug
/// stays in front (it's showing why a text didn't go). Sends nothing.
#[tauri::command]
pub async fn quick_text_done(app: tauri::AppHandle, give_back: bool) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || crate::quick_text::done(&app, give_back))
        .await
        .map_err(|e| e.to_string())
}

/// Voice typing's state. With `languages` (Settings), the speech languages installed on this PC
/// are listed too, the first time it's asked, so the list is there before voice typing is on.
/// Off the main thread: listing recognizers waits for the voice thread.
#[tauri::command]
pub async fn voice_status(languages: bool) -> Result<crate::voice::VoiceStatus> {
    tauri::async_runtime::spawn_blocking(move || {
        if languages {
            crate::voice::refresh_languages()
        } else {
            crate::voice::status()
        }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Turn voice typing on (with one of the offered shortcuts and an installed language) or off,
/// and save the choice. Says whether another app holds the shortcut, or whether this PC has no
/// speech recognizer. Off the main thread: it waits for the voice threads.
#[tauri::command]
pub async fn set_voice_typing(
    enabled: bool,
    keys: String,
    language: Option<String>,
) -> Result<crate::voice::VoiceStatus> {
    tauri::async_runtime::spawn_blocking(move || crate::voice::set(enabled, &keys, language.as_deref()))
        .await
        .map_err(|e| e.to_string())
}

/// Pick voice typing's engine: "accurate" (whisper.cpp with the English model, the default),
/// "mostAccurate" (whisper.cpp with the multilingual model) or "basic" (Windows' own recognizer),
/// and save it. A whisper.cpp engine's model starts downloading if it isn't here.
#[tauri::command]
pub async fn set_voice_engine(engine: String) -> Result<crate::voice::VoiceStatus> {
    use crate::voice::engine::EngineChoice;
    let choice = match engine.as_str() {
        "accurate" => EngineChoice::Accurate,
        "mostAccurate" => EngineChoice::MostAccurate,
        "basic" => EngineChoice::Basic,
        other => return Err(format!("unknown voice engine: {other}")),
    };
    tauri::async_runtime::spawn_blocking(move || crate::voice::set_engine(choice))
        .await
        .map_err(|e| e.to_string())
}

fn voice_model(model: &str) -> Result<crate::voice::model::ModelId> {
    crate::voice::model::ModelId::parse(model).ok_or_else(|| format!("unknown speech model: {model}"))
}

/// Download one of voice typing's speech models ("accurate" or "mostAccurate"), or resume a paused
/// download. Returns at once; progress arrives as `voice-status` events.
#[tauri::command]
pub async fn voice_model_download(model: String) -> Result<crate::voice::VoiceStatus> {
    let id = voice_model(&model)?;
    tauri::async_runtime::spawn_blocking(move || crate::voice::download_model(id))
        .await
        .map_err(|e| e.to_string())
}

/// Cancel a speech model's download (what it had is deleted, and it isn't started again by itself).
#[tauri::command]
pub async fn voice_model_cancel(model: String) -> Result<crate::voice::VoiceStatus> {
    let id = voice_model(&model)?;
    tauri::async_runtime::spawn_blocking(move || crate::voice::cancel_download(id))
        .await
        .map_err(|e| e.to_string())
}

/// Delete every downloaded speech model (Settings' "Delete downloaded models").
#[tauri::command]
pub async fn voice_models_delete() -> Result<crate::voice::VoiceStatus> {
    tauri::async_runtime::spawn_blocking(crate::voice::delete_models)
        .await
        .map_err(|e| e.to_string())
}

/// The language Most accurate listens in ("auto" or a code from voiceSpokenLanguages.json).
#[tauri::command]
pub async fn set_voice_spoken_language(language: String) -> Result<crate::voice::VoiceStatus> {
    tauri::async_runtime::spawn_blocking(move || crate::voice::set_spoken_language(&language))
        .await
        .map_err(|e| e.to_string())
}

/// Whether contacts' names are hints for the whisper.cpp engines.
#[tauri::command]
pub async fn set_voice_contact_hints(on: bool) -> Result<crate::voice::VoiceStatus> {
    tauri::async_runtime::spawn_blocking(move || crate::voice::set_contact_hints(on))
        .await
        .map_err(|e| e.to_string())
}

/// The personal dictionary.
#[tauri::command]
pub async fn voice_dictionary() -> Result<Vec<String>> {
    tauri::async_runtime::spawn_blocking(crate::voice::dictionary)
        .await
        .map_err(|e| e.to_string())
}

/// Save the personal dictionary; answers with it as saved (tidied, without duplicates).
#[tauri::command]
pub async fn set_voice_dictionary(words: Vec<String>) -> Result<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || crate::voice::set_dictionary(&words))
        .await
        .map_err(|e| e.to_string())
}

/// The "Get voice typing ready now?" card has been on screen: it never shows by itself again.
#[tauri::command]
pub async fn voice_ready_prompt_shown() -> Result<crate::voice::VoiceStatus> {
    tauri::async_runtime::spawn_blocking(crate::voice::ready_prompt_shown)
        .await
        .map_err(|e| e.to_string())
}

/// Settings safe to print in a support report: scalar on/off flags, never the "seen"
/// conversation map (its keys embed contact names) or anything carrying message content.
const DIAGNOSTIC_SETTINGS: &[&str] = &[
    "advertise",
    "ui.toasts",
    "ui.doNotDisturb",
    "ui.closeToTray",
    "ui.appIcons",
    "ui.albumArt",
    "ui.dialing",
    "ui.pauseMediaOnCall",
    "ui.notificationsOnly",
    "ui.autoCopyCodes",
    "ui.typeCodeHotkey",
    "ui.typeCodeKeys",
    "ui.voiceTyping",
    "ui.voiceKeys",
    "ui.voiceLanguage",
    "ui.voiceEngine",
    "ui.voiceModelOffered",
    "ui.voiceSpokenLanguage",
    "ui.voiceContactHints",
    "ui.voiceReadyPrompt",
    "ui.zoom",
    "ui.onboarded",
    "ui.seenSince",
];

/// Settings › About › Report a problem (and the "didn't close normally" notice): GitHub's bug
/// report form in the browser, filled in with the version and Windows version. The window copies
/// the diagnostics to the clipboard first, for the person to read through and paste. Nothing is
/// sent by tug.
#[tauri::command]
pub fn report_problem(app: tauri::AppHandle, unclean: bool) -> Result<()> {
    let version = app.package_info().version.to_string();
    let url = crate::report::issue_url(&version, &crate::diagnostics::os_version(), unclean);
    log::info!(
        "report: opening the bug report form{}",
        if unclean { " (didn't close normally)" } else { "" }
    );
    open_in_browser(&url)
}

/// At startup, from the window: this version's last run didn't close normally and tug hasn't
/// offered a report for it yet. Answers the version once (and remembers it offered); `None` after.
#[tauri::command]
pub fn unclean_exit(app: tauri::AppHandle, state: State<'_, AppState>) -> Option<String> {
    use crate::report;
    let current = app.package_info().version.to_string();
    let offered = state.shared.store.setting(report::OFFERED_SETTING).ok().flatten();
    if !report::offer_unclean(report::last_run(), &current, offered.as_deref()) {
        return None;
    }
    if let Err(e) = state.shared.store.set_setting(report::OFFERED_SETTING, &current) {
        log::warn!("report: couldn't remember offering: {e}");
    }
    Some(current)
}

/// Build the "Copy diagnostics" report and put it on the clipboard, returning it too so the UI
/// can confirm. Sync for the same STA reason as `copy_text`. Message bodies, phone numbers,
/// contact names and emails never reach it: the status snapshot carries none, the settings are
/// an allowlist, and the log tail is redacted line by line.
#[tauri::command]
pub fn copy_diagnostics(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<String> {
    use crate::diagnostics::{self, Report};
    use tauri::Manager;

    let status = state.shared.status();
    // The phone's name often names a person ("Jordan's iPhone"): keep it out of the report.
    let phone_names: Vec<String> = status
        .device
        .iter()
        .map(|d| d.name.clone())
        .chain(status.texts_device.clone())
        .collect();
    let status_json =
        serde_json::to_string_pretty(&diagnostics::anonymize_status(&status)).map_err(|e| e.to_string())?;
    let bluetooth = diagnostics::bluetooth_summary(&status);
    let windows_version = diagnostics::os_version();

    let raw = state.shared.store.settings().map_err(|e| e.to_string())?;
    let mut settings: Vec<(String, String)> = DIAGNOSTIC_SETTINGS
        .iter()
        .filter_map(|k| raw.get(*k).map(|v| (k.to_string(), v.clone())))
        .collect();
    // Muted apps as a count only (the bundle ids themselves aren't sensitive, but the count is
    // all support needs).
    if let Some(v) = raw.get("ui.mutedApps") {
        let count = serde_json::from_str::<Vec<String>>(v).map(|a| a.len()).unwrap_or(0);
        settings.push(("ui.mutedApps".to_string(), format!("{count} muted")));
    }

    let log_lines = app
        .path()
        .app_log_dir()
        .map(|dir| diagnostics::recent_log_lines(&dir, diagnostics::LOG_TAIL_LINES))
        .unwrap_or_default();

    let app_version = app.package_info().version.to_string();
    let report = Report {
        app_version: &app_version,
        windows_version: &windows_version,
        bluetooth: &bluetooth,
        status_json: &status_json,
        settings: &settings,
        log_lines: &log_lines,
        phone_names: &phone_names,
        user: &diagnostics::WindowsUser::current(),
    }
    .render();
    // The latest Bluetooth inventory (privacy-safe by construction: UUIDs, names, counts).
    let inventory = crate::bt_inventory::diagnostics_section(crate::bt_inventory::last_report().as_ref());
    let report = format!("{report}\n{inventory}");

    crate::clipboard::set_text(&report)?;
    Ok(report)
}

/// The Bluetooth inventory: what the iPhone exposes to tug (GATT services, Device Information,
/// time, battery, AMS/ANCS, PBAP/MAP, SDP, link). Runs it now (also logging it as `bt-inventory:`)
/// or joins the one already running. Privacy-safe: no names, numbers or message text.
#[tauri::command]
pub async fn bt_inventory(state: State<'_, AppState>) -> Result<crate::bt_inventory::BtInventory> {
    let (reply, rx) = tokio::sync::oneshot::channel();
    state.ble.send(Command::Inventory { reply });
    rx.await.map_err(|_| "Bluetooth service stopped".to_string())
}

/// Open tug's log folder in Explorer, so the owner can attach the files to a support message.
#[tauri::command]
pub fn open_logs_folder(app: tauri::AppHandle) -> Result<()> {
    use tauri::Manager;
    let dir = app.path().app_log_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::process::Command::new("explorer.exe")
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn refresh_messages(state: State<'_, AppState>) {
    if let Some(map) = state.shared.map.get() {
        map.refresh();
    }
}

/// UI preferences only; Bluetooth settings go through their own commands.
const UI_SETTING_PREFIX: &str = "ui.";

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<HashMap<String, String>> {
    let mut all = state.shared.store.settings().map_err(|e| e.to_string())?;
    all.retain(|k, _| k.starts_with(UI_SETTING_PREFIX) || k == crate::state::keys::ADVERTISE);
    Ok(all)
}

#[tauri::command]
pub fn set_setting(state: State<'_, AppState>, key: String, value: String) -> Result<()> {
    if !key.starts_with(UI_SETTING_PREFIX) {
        return Err(format!("{key} is not a UI setting"));
    }
    state
        .shared
        .store
        .set_setting(&key, &value)
        .map_err(|e| e.to_string())?;
    // Notifications and codes only: message access closes or opens at once.
    if key == crate::map::service::ONLY_NOTIFICATIONS {
        let off = crate::map::service::texts_off(Some(&value));
        state.shared.update_status(|s| s.texts_off = off);
        if let Some(map) = state.shared.map.get() {
            map.phone_linked();
        }
    }
    // Hide previews while sharing: the watcher follows the switch at once (off shows everything).
    #[cfg(windows)]
    if key == crate::share_privacy::SETTING {
        crate::share_privacy::set_enabled(crate::share_privacy::enabled_from_setting(Some(&value)));
    }
    // Focus mode: the watcher starts or stops looking at once (off ends any focus now).
    #[cfg(windows)]
    if key == crate::focus_mode::SETTING {
        crate::focus_mode::set_settings(crate::focus_mode::FocusSettings::from_setting(Some(&value)));
    }
    // Pop-ups off: Focus mode has nothing to hold, so its watcher stops looking.
    #[cfg(windows)]
    if key == crate::focus_mode::TOASTS_SETTING {
        crate::focus_mode::set_toasts(crate::focus_mode::toasts_on(Some(&value)));
    }
    // The bar: its switch, its place, and what was read.
    #[cfg(windows)]
    crate::bar::look_again();
    Ok(())
}

/// Whether tug starts with Windows. The registry entry (this user's Run key, see autostart.rs)
/// is the source of truth, so the Settings switch reads this rather than a stored preference.
#[tauri::command]
pub fn get_autostart() -> Result<bool> {
    crate::autostart::enabled()
}

/// Turn "start with Windows" on or off. On writes this user's entry (quoted path) that launches
/// tug with `--minimized`, so it comes up hidden in the tray.
#[tauri::command]
pub fn set_autostart(enabled: bool) -> Result<()> {
    crate::autostart::set(enabled)
}

/// The PC's region from Windows' Region setting (e.g. "US", "AU"), so the UI reads numbers typed
/// without a country code the same way the Rust side does. None when Windows doesn't say.
#[tauri::command]
pub fn pc_region() -> Option<String> {
    crate::map::address::pc_region().map(str::to_string)
}

/// An uncaught frontend error (window.onerror, an unhandled promise rejection, or a Vue error),
/// forwarded so a window crash leaves a trace in the log; or a "note" that the window had to repair
/// its state (a text it never got the event for). Logged at warn, redacted and rate-limited
/// (see `frontend_log`); the frontend only ever sends the error's name, a trimmed message and the
/// top of the stack, never a message body or a phone number.
#[tauri::command]
pub fn log_frontend_error(kind: String, name: String, message: String, source: String) {
    use std::sync::{Mutex, OnceLock};
    static LIMITER: OnceLock<Mutex<crate::frontend_log::RateLimiter>> = OnceLock::new();
    let limiter = LIMITER.get_or_init(|| Mutex::new(crate::frontend_log::RateLimiter::default()));
    let allowed = limiter
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .allow(std::time::Instant::now());
    if allowed {
        log::warn!("{}", crate::frontend_log::summary(&kind, &name, &message, &source));
    }
}

// --- Tugboat (phone <-> PC over the local Wi-Fi; see tugboat/mod.rs) ---

/// Open Tugboat: a fresh secret and port, and the QR code to scan. Returns the session already
/// open if there is one.
#[tauri::command]
pub async fn tugboat_start(state: State<'_, AppState>) -> Result<TugboatStatus> {
    state.tugboat.start().await
}

/// Close Tugboat: stop listening, invalidate the secret, remove unfinished uploads.
#[tauri::command]
pub async fn tugboat_stop(state: State<'_, AppState>) -> Result<()> {
    state.tugboat.stop(None).await;
    Ok(())
}

#[tauri::command]
pub fn tugboat_status(state: State<'_, AppState>) -> TugboatStatus {
    state.tugboat.status()
}

/// "Copy link" in the Tugboat panel: the QR link, kept out of clipboard history and sync. Sync on
/// purpose, like `copy_text`: the WinRT clipboard needs the main (STA) thread. (Files dropped onto
/// tug are offered from Rust, in lib.rs; no command takes a path from the page.)
#[tauri::command]
pub fn tugboat_copy_link(state: State<'_, AppState>) -> Result<()> {
    state.tugboat.copy_link()
}

/// "Choose files" in the Tugboat panel: Windows' file picker, then offer what was picked.
#[tauri::command]
pub async fn tugboat_pick_files(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<Vec<Skipped>> {
    use tauri_plugin_dialog::DialogExt;
    let picked = tauri::async_runtime::spawn_blocking(move || app.dialog().file().blocking_pick_files())
        .await
        .map_err(|e| e.to_string())?;
    let paths: Vec<std::path::PathBuf> = picked
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| p.into_path().ok())
        .collect();
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    state.tugboat.offer(paths).await
}

#[tauri::command]
pub fn tugboat_remove_offer(state: State<'_, AppState>, id: String) {
    state.tugboat.remove_offer(&id);
}

/// Text for the phone to copy (empty clears it).
#[tauri::command]
pub fn tugboat_send_text(state: State<'_, AppState>, text: String) -> Result<()> {
    state.tugboat.send_text(&text)
}

/// "Send clipboard to iPhone" (Ctrl+K, the tray, the Tugboat panel): the clipboard as it is now,
/// held for the phone for up to two minutes, opening Tugboat if it's off. The status says whether
/// the phone has it yet; a "tugboat-clip" event says when it gets it (or doesn't in time).
#[tauri::command]
pub async fn tugboat_send_clipboard(state: State<'_, AppState>) -> Result<TugboatStatus> {
    state.tugboat.send_clipboard().await
}

/// Open the Tugboat folder, or select one file Tugboat saved this session.
#[tauri::command]
pub fn tugboat_open_folder(state: State<'_, AppState>, path: Option<String>) -> Result<()> {
    state.tugboat.open_folder(path.as_deref())
}

// --- Developer tools (the bridge for AI tools and the `tug` command; see devtools/mod.rs) ---

use crate::devtools::DevToolsStatus;

#[tauri::command]
pub fn devtools_status(state: State<'_, AppState>) -> DevToolsStatus {
    state.devtools.status()
}

/// Settings › Developer tools › "Let AI tools use tug".
#[tauri::command]
pub fn devtools_set_enabled(state: State<'_, AppState>, enabled: bool) -> Result<DevToolsStatus> {
    state.devtools.set_enabled(enabled)
}

#[tauri::command]
pub fn devtools_set_permission(state: State<'_, AppState>, key: String, on: bool) -> Result<DevToolsStatus> {
    state.devtools.set_permission(&key, on)
}

/// "Revoke access": a new token; connected AI tools must be restarted.
#[tauri::command]
pub fn devtools_revoke(state: State<'_, AppState>) -> Result<DevToolsStatus> {
    state.devtools.revoke()
}

/// The confirmation card's Send (`send: true`) or Don't send.
#[tauri::command]
pub fn devtools_confirm(state: State<'_, AppState>, id: u64, send: bool) {
    state.devtools.confirm(id, send);
}

/// "Add tug to PATH" / "Remove from PATH" (the user's own PATH only). Off the main thread: telling
/// running apps PATH changed waits up to 2 s on each one that's slow to answer.
#[tauri::command]
pub async fn devtools_set_on_path(state: State<'_, AppState>, on: bool) -> Result<DevToolsStatus> {
    let devtools = state.devtools.clone();
    tauri::async_runtime::spawn_blocking(move || devtools.add_to_path(on))
        .await
        .map_err(|e| e.to_string())?
}

// --- Settings › Developer tools › Phone screen (phone_link/setup.rs) ---

use crate::phone_link::setup::PhoneLinkStatus;

#[tauri::command]
pub fn phone_link_status(state: State<'_, AppState>) -> PhoneLinkStatus {
    state.phone.status()
}

/// Ask the phone how far the setup is.
#[tauri::command]
pub async fn phone_link_check(state: State<'_, AppState>) -> Result<PhoneLinkStatus> {
    Ok(state.phone.check().await)
}

/// Windows' file picker for the agent-iphone program. `None` if nothing was picked.
#[tauri::command]
pub async fn phone_link_pick(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<Option<PhoneLinkStatus>> {
    use tauri_plugin_dialog::DialogExt;
    let phone = state.phone.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let picked = app
            .dialog()
            .file()
            .add_filter("agent-iphone", &["exe"])
            .blocking_pick_file()
            .and_then(|p| p.into_path().ok());
        picked.map(|p| phone.choose(&p)).transpose()
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Windows' folder picker for Apple's screen tools. `None` if nothing was picked.
#[tauri::command]
pub async fn phone_link_pick_tools(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<PhoneLinkStatus>> {
    use tauri_plugin_dialog::DialogExt;
    let phone = state.phone.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let picked = app.dialog().file().blocking_pick_folder();
        let picked = picked.and_then(|p| p.into_path().ok());
        picked.map(|p| phone.choose_tools(&p)).transpose()
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn phone_link_set_host(state: State<'_, AppState>, host: String) -> Result<PhoneLinkStatus> {
    state.phone.set_host(&host)
}

/// "Find it": the iPhone's address on this Wi-Fi.
#[tauri::command]
pub async fn phone_link_find(state: State<'_, AppState>) -> Result<PhoneLinkStatus> {
    state.phone.find().await
}

/// "Pair without a cable" (phone_link/air_pair.rs): show this PC to iPhones on the home network until
/// one has paired. What happens comes as `air-pair` events.
#[tauri::command]
pub fn air_pair_start(window: tauri::WebviewWindow, state: State<'_, AppState>) -> Result<()> {
    only_main(window.label())?;
    let known = state.shared.status().device.and_then(|d| d.model);
    state.air_pair.start(known);
    Ok(())
}

/// Cancel, or its panel closed.
#[tauri::command]
pub fn air_pair_stop(window: tauri::WebviewWindow, state: State<'_, AppState>) -> Result<()> {
    only_main(window.label())?;
    state.air_pair.stop();
    Ok(())
}

/// What Windows still has to allow before a phone can reach this PC (`network_access.rs`).
#[tauri::command]
pub async fn network_access() -> Result<crate::network_access::NetworkAccess> {
    tauri::async_runtime::spawn_blocking(crate::network_access::check)
        .await
        .map_err(|e| e.to_string())
}

/// Have Windows ask the owner for it, once.
#[tauri::command]
pub async fn allow_network(window: tauri::WebviewWindow) -> Result<crate::network_access::Allowed> {
    only_main(window.label())?;
    #[cfg(windows)]
    let handle = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    #[cfg(not(windows))]
    let handle = 0;
    tauri::async_runtime::spawn_blocking(move || crate::network_access::allow(handle))
        .await
        .map_err(|e| e.to_string())
}

/// Only a click in Pickup's main window may pair a phone, or have Windows asked for anything.
fn only_main(label: &str) -> Result<()> {
    match label {
        "main" => Ok(()),
        _ => Err("Only Pickup's own window can do that.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::{clear_stored_history, is_http_url, only_main};

    #[test]
    fn only_the_main_window_can_pair_a_phone_or_ask_windows() {
        // Each checks its window before anything else.
        let source = include_str!("commands.rs");
        for command in ["air_pair_start", "air_pair_stop", "allow_network"] {
            let body = source.split(&format!("fn {command}(window: ")).nth(1).unwrap();
            let first = body
                .split_once("{\n")
                .or(body.split_once("{\r\n"))
                .unwrap()
                .1
                .trim_start();
            assert!(first.starts_with("only_main(window.label())?;"), "{command}");
        }
        // And the bridge (the `pickup` command, AI tools, the extension) has no word for it.
        for bridge in [include_str!("devtools/mod.rs"), include_str!("devtools/tools.rs")] {
            assert!(!bridge.contains("allow_network") && !bridge.contains("network_access"));
        }
        assert!(only_main("main").is_ok());
        for other in [crate::sign_in::LABEL, "", "Main", "main2"] {
            assert!(only_main(other).is_err(), "{other}");
        }
    }

    #[test]
    fn clearing_history_takes_imported_texts_and_their_photos() {
        use crate::backup::files;
        let store = crate::store::Store::in_memory().unwrap();
        let local = crate::backup::discover::tests::temp_dir("clear-history");
        {
            let conn = store.conn();
            conn.execute_batch(
                "INSERT INTO messages (source, handle, direction, address, body, received_at, status)
                 VALUES ('iphone-backup', 'GUID-1', 'in', '+15550100001', 'from the backup', 1000, 'received'),
                        ('iphone-map', 'H1', 'in', '+15550100001', 'over Bluetooth', 2000, 'received');
                 INSERT INTO message_attachments (message_id, source, source_key, kind, ext, file)
                 VALUES (1, 'iphone-backup', 'ATT-1', 'photo', 'jpg', 'x');",
            )
            .unwrap();
        }
        let tmp = files::TempDir::create(&local).unwrap();
        std::fs::write(tmp.file("a"), b"photo").unwrap();
        let key = files::adopt(&local, &tmp.file("a"), &[0xAB; 32], "jpg").unwrap();
        assert!(files::attachment_path(&local, &key).unwrap().exists());

        clear_stored_history(&store, &local).unwrap();
        assert!(store.recent_messages(10).unwrap().is_empty());
        let left: i64 = store
            .conn()
            .query_row(
                "SELECT count(*) FROM messages WHERE source = 'iphone-backup'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0, "imported history goes completely");
        assert!(!local.join(files::ATTACHMENTS_DIR).exists(), "and its photos with it");
        drop(tmp);
        std::fs::remove_dir_all(&local).unwrap();
    }

    #[test]
    fn accepts_http_and_https_with_a_host() {
        assert!(is_http_url("https://mail.google.com/mail/u/0/#inbox"));
        assert!(is_http_url("http://example.com"));
        assert!(is_http_url("https://x.com/notifications"));
        assert!(is_http_url("https://host:8443/path?q=1#frag"));
        assert!(is_http_url("HTTPS://Example.com")); // scheme is case-insensitive
                                                     // A percent-encoded Gmail search is a real query we build.
        assert!(is_http_url(
            "https://mail.google.com/mail/u/0/#search/from%3A%22Jane%20Doe%22"
        ));
    }

    #[test]
    fn rejects_non_web_schemes() {
        assert!(!is_http_url("file:///C:/Windows/System32/calc.exe"));
        assert!(!is_http_url("javascript:alert(1)"));
        assert!(!is_http_url("ms-settings:bluetooth"));
        assert!(!is_http_url("ftp://example.com"));
        assert!(!is_http_url("mailto:someone@example.com"));
        assert!(!is_http_url("example.com")); // no scheme
    }

    #[test]
    fn rejects_missing_host() {
        assert!(!is_http_url("https://"));
        assert!(!is_http_url("http:///just/a/path"));
        assert!(!is_http_url("https://user@"));
    }

    #[test]
    fn rejects_whitespace_and_control_chars() {
        assert!(!is_http_url("https://example.com/a b"));
        assert!(!is_http_url("https://example.com /x")); // would split into a second arg
        assert!(!is_http_url("https://exa\nmple.com"));
        assert!(!is_http_url("https://example.com\t"));
    }
}
