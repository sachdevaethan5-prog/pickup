// Typed wrappers over the Tauri commands in src-tauri/src/commands.rs.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { SettingsSection } from "../stores/tug";
import type {
  AuthenticatorStatus,
  LiveCodes,
  AppName,
  AttachmentPreview,
  BackupImported,
  BackupInfo,
  BackupStatus,
  BtInventory,
  CallBackDone,
  CallRecord,
  CodeFilled,
  CodeHotkeyStatus,
  Contact,
  SearchResults,
  ShareState,
  SignIn,
  SignInAnswered,
  SignInDoing,
  FocusState,
  SmsMessage,
  GroupSending,
  TextGroup,
  ToGroup,
  DeviceStatus,
  DevToolsConfirm,
  DevToolsStatus,
  AirPairing,
  PhoneLinkStatus,
  TugboatClipEvent,
  TugboatSkipped,
  TugboatStatus,
  TugboatTextArrived,
  DesktopPlaced,
  DesktopShape,
  DesktopShown,
  DiscoveredDevice,
  MediaCommand,
  NowPlaying,
  PairingRequest,
  PhoneCalls,
  PcAudioStatus,
  PhoneNotification,
  PopupPress,
  QuickAction,
  ToastPressed,
  ToastSpec,
  UpdateApplyAnswer,
  UpdateStatus,
  VoiceEngine,
  VoiceModelId,
  VoiceStatus,
  VoiceTyped,
} from "../types/protocol";

export const api = {
  getStatus: () => invoke<DeviceStatus>("get_status"),
  getNowPlaying: () => invoke<NowPlaying>("get_now_playing"),
  listNotifications: (limit: number, beforeId?: number) =>
    invoke<PhoneNotification[]>("list_notifications", { limit, beforeId: beforeId ?? null }),
  searchNotifications: (query: string, limit: number) =>
    invoke<PhoneNotification[]>("search_notifications", { query, limit }),
  clearHistory: () => invoke<void>("clear_history"),
  /** Back from a missed call's notification, or from a call in the list that came through an app. */
  callBack: (from: { id: number } | { call: CallRecord }) => invoke<CallBackDone>("call_back", from),
  /** `record`: a ringing call is answered, and recorded once its sound is on this PC. */
  performAction: (id: number, positive: boolean, record = false) => invoke<void>("perform_action", { id, positive, record }),
  mediaCommand: (command: MediaCommand) => invoke<void>("media_command", { command }),
  startDiscovery: () => invoke<void>("start_discovery"),
  stopDiscovery: () => invoke<void>("stop_discovery"),
  /** Re-run the iPhone inquiry without disturbing the LE watcher or rows already listed. */
  rescanDiscovery: () => invoke<void>("rescan_discovery"),
  /** Unpair a leftover phone's LE and Classic bonds, then keep scanning so it shows up fresh. */
  removePairing: (id: string) => invoke<void>("remove_pairing", { id }),
  pairDevice: (id: string) => invoke<void>("pair_device", { id }),
  confirmPairing: (accept: boolean) => invoke<void>("confirm_pairing", { accept }),
  useDevice: (id: string) => invoke<void>("use_device", { id }),
  forgetDevice: () => invoke<void>("forget_device"),
  // --- Play iPhone audio on this PC ---
  pcAudioStatus: () => invoke<PcAudioStatus>("pc_audio_status"),
  /** Play on this PC (true) or Stop. Turning on answers "connecting"; the outcome comes as `pc-audio`. */
  pcAudioSet: (on: boolean) => invoke<PcAudioStatus>("pc_audio_set", { on }),
  /** "Turn on automatically when my iPhone connects", for the phone tug uses now. */
  pcAudioSetAuto: (on: boolean) => invoke<PcAudioStatus>("pc_audio_set_auto", { on }),
  // --- Pause music and videos on this PC while the iPhone rings (lib/callPause) ---
  /** Pause what's playing on this PC; answers how many things tug holds paused. */
  pcMediaPause: () => invoke<number>("pc_media_pause"),
  /** Play again what tug paused and nobody changed since; answers how many played. */
  pcMediaResume: () => invoke<number>("pc_media_resume"),
  /** Let go of what tug paused, leaving it paused. */
  pcMediaRelease: () => invoke<void>("pc_media_release"),
  /** Pair the iPhone's Classic (texts) side from inside tug; the PIN shows via pairing-request. */
  pairTexts: () => invoke<void>("pair_texts"),
  setAdvertising: (enabled: boolean) => invoke<void>("set_advertising", { enabled }),
  getSettings: () => invoke<Record<string, string>>("get_settings"),
  /** The carrier of each of the phone's lines, null where its SIM doesn't say. */
  phoneLines: () => invoke<(string | null)[]>("phone_lines"),
  setSetting: (key: string, value: string) => invoke<void>("set_setting", { key, value }),
  /** Whether tug starts with Windows (reads the actual registry entry). */
  getAutostart: () => invoke<boolean>("get_autostart"),
  setAutostart: (enabled: boolean) => invoke<void>("set_autostart", { enabled }),
  listMessages: (limit: number) => invoke<SmsMessage[]>("list_messages", { limit }),
  getContacts: () => invoke<Contact[]>("get_contacts"),
  /** Resolves with the stored message even when the phone didn't take it (status "failed"); throws only when nothing was recorded. */
  sendMessage: (address: string, text: string, answering: number | null = null) =>
    invoke<SmsMessage>("send_message", { address, text, answering }),
  textGroups: () => invoke<TextGroup[]>("text_groups"),
  groupMessages: (group: number) => invoke<SmsMessage[]>("group_messages", { group }),
  /** `setConversationHidden` for a group. */
  setGroupHidden: (group: number, undoAt: number | null) => invoke<number>("set_group_hidden", { group, undoAt }),
  /** Its id from now on, or null when another group has that name and `together` didn't say to make them one. */
  nameTextGroup: (group: number, name: string, together: boolean) =>
    invoke<number | null>("name_text_group", { group, name, together }),
  /** The group whose conversation is open, so what its text waits for isn't also said on the desktop. */
  readsGroup: (group: number | null) => invoke<void>("reads_group", { group }),
  /** Look on the iPhone's screen who is in it, and which texts are its. How many people are new. */
  readTextGroup: (group: number) => invoke<number>("read_text_group", { group }),
  /** Answer a group on the iPhone's screen. Throws only when nothing was recorded. */
  sendToGroup: (group: number, text: string) => invoke<ToGroup>("send_to_group", { group, text }),
  /** "Don't send", for one that waits for the iPhone to be unlocked. */
  dontSendToGroup: (id: number) => invoke<void>("dont_send_to_group", { id }),
  retryToGroup: (id: number) => invoke<ToGroup>("retry_to_group", { id }),
  /** Send a failed message again: the same message, to the same number. */
  retryMessage: (id: number) => invoke<SmsMessage>("retry_message", { id }),
  refreshMessages: () => invoke<void>("refresh_messages"),
  copyText: (text: string) => invoke<void>("copy_text", { text }),
  /** Code fill: a verification code (digits only) onto the clipboard, out of history and sync, cleared after 2 minutes. */
  copyCodePrivately: (code: string) => invoke<void>("copy_code", { code }),
  /** What the sign-in window shows (null once it's closed), and its close button. */
  signInShowing: () => invoke<SignIn | null>("sign_in_showing"),
  signInDismiss: () => invoke<void>("sign_in_dismiss"),
  /** Pickup's window on the desktop, for calls and pop-ups. */
  desktopShowing: () => invoke<DesktopShown>("desktop_showing"),
  /** A call that didn't ring here is going on: may it come up? */
  desktopAsk: () => invoke<void>("desktop_ask"),
  desktopDismiss: () => invoke<void>("desktop_dismiss"),
  /** What was told is drawn, and this big. That brings the window up. A click beside the `shapes` goes to what's behind it. */
  desktopSize: (width: number, height: number, shapes: DesktopShape[]) => invoke<DesktopPlaced>("desktop_size", { width, height, shapes }),
  /** Drawn over the bar, so that can go. */
  desktopDrawn: () => invoke<void>("desktop_drawn"),
  desktopDrag: (drag: "grab" | "move" | "drop") => invoke<DesktopPlaced>("desktop_drag", { drag }),
  desktopNote: () => invoke<void>("desktop_note"),
  desktopPress: (key: number, press: PopupPress) => invoke<void>("desktop_press", { key, press }),
  /** Whether there's a half-written reply in that one. Never what it says. */
  desktopTyping: (key: number, on: boolean) => invoke<void>("desktop_typing", { key, on }),
  /** Someone is in a reply box, the only thing there that needs the keyboard. Off gives it back. */
  desktopKeyboard: (on: boolean) => invoke<void>("desktop_keyboard", { on }),
  /** This PC's own authenticator codes. A setup key goes in with `authenticatorAdd` and never comes back. */
  authenticatorStatus: () => invoke<AuthenticatorStatus>("authenticator_status"),
  authenticatorCodes: () => invoke<LiveCodes>("authenticator_codes"),
  /** What a pasted key or link is for; throws a sentence if it can't be used. */
  authenticatorRead: (setup: string) => invoke<{ name: string; sites: string[] }>("authenticator_read", { setup }),
  authenticatorSites: (name: string) => invoke<string[]>("authenticator_sites", { name }),
  authenticatorAdd: (setup: string, name: string, sites: string[]) => invoke<number>("authenticator_add", { setup, name, sites }),
  authenticatorSetFill: (id: number, on: boolean) => invoke<void>("authenticator_set_fill", { id, on }),
  authenticatorSetSites: (id: number, sites: string[]) => invoke<void>("authenticator_set_sites", { id, sites }),
  authenticatorRemove: (id: number) => invoke<void>("authenticator_remove", { id }),
  /** Keep the list that can't be read under another name and start a new one. */
  authenticatorStartOver: () => invoke<void>("authenticator_start_over"),
  authenticatorCopy: (id: number) => invoke<void>("authenticator_copy", { id }),
  /** From the sign-in window: type the code into the box that asked, or copy it if that's gone. */
  authenticatorUse: (id: number) => invoke<void>("authenticator_use", { id }),
  /** Press Approve or Deny on the phone's own screen (`SignIn.onScreen`), with the digits once it has asked for them. */
  signInAnswer: (approve: boolean, number: string | null) => invoke<SignInAnswered>("sign_in_answer", { approve, number }),
  codeHotkeyStatus: () => invoke<CodeHotkeyStatus>("code_hotkey_status"),
  /** Taskbar quick actions waiting to run, oldest first; taking them clears them (each runs once). */
  takeQuickActions: () => invoke<QuickAction[]>("take_quick_actions"),
  /** Register the type-the-code shortcut (or unregister it); says if another app holds it. */
  setCodeHotkey: (enabled: boolean, keys: string) => invoke<CodeHotkeyStatus>("set_code_hotkey", { enabled, keys }),
  quickTextHotkeyStatus: () => invoke<CodeHotkeyStatus>("quick_text_hotkey_status"),
  /** Register the quick text shortcut (or unregister it); says if another app holds it. */
  setQuickTextHotkey: (enabled: boolean, keys: string) =>
    invoke<CodeHotkeyStatus>("set_quick_text_hotkey", { enabled, keys }),
  /** The quick text composer closed: with `giveBack`, the app the shortcut was pressed in gets the keyboard back. Sends nothing. */
  quickTextDone: (giveBack: boolean) => invoke<void>("quick_text_done", { giveBack }),
  /** Voice typing's state; with `languages`, the speech languages installed on this PC too (Settings). */
  voiceStatus: (languages: boolean) => invoke<VoiceStatus>("voice_status", { languages }),
  /** Turn voice typing on (shortcut, language) or off, and save it; says if the shortcut is taken or no language is installed. */
  setVoiceTyping: (enabled: boolean, keys: string, language: string | null) =>
    invoke<VoiceStatus>("set_voice_typing", { enabled, keys, language }),
  /** Pick voice typing's engine and save it; a whisper.cpp engine's model starts downloading if it isn't here. */
  setVoiceEngine: (engine: VoiceEngine) => invoke<VoiceStatus>("set_voice_engine", { engine }),
  /** Download (or resume) a speech model; progress comes as `voice-status` events. */
  voiceModelDownload: (model: VoiceModelId) => invoke<VoiceStatus>("voice_model_download", { model }),
  /** Cancel a speech model download (what it had is deleted, and it isn't started again by itself). */
  voiceModelCancel: (model: VoiceModelId) => invoke<VoiceStatus>("voice_model_cancel", { model }),
  /** Delete every downloaded speech model (and paused downloads); Basic listens until one is downloaded again. */
  voiceModelsDelete: () => invoke<VoiceStatus>("voice_models_delete"),
  /** The language Most accurate listens in ("auto" or a code from voiceSpokenLanguages.json). */
  setVoiceSpokenLanguage: (language: string) => invoke<VoiceStatus>("set_voice_spoken_language", { language }),
  /** Whether contacts' names help the whisper.cpp engines spell them. */
  setVoiceContactHints: (on: boolean) => invoke<VoiceStatus>("set_voice_contact_hints", { on }),
  /** The personal dictionary: words and names voice typing should spell the person's way. */
  voiceDictionary: () => invoke<string[]>("voice_dictionary"),
  /** Save the personal dictionary; answers with it as saved (tidied, without duplicates). */
  setVoiceDictionary: (words: string[]) => invoke<string[]>("set_voice_dictionary", { words }),
  /** The "Get voice typing ready now?" card has been shown: it never shows by itself again. */
  voiceReadyPromptShown: () => invoke<VoiceStatus>("voice_ready_prompt_shown"),
  /** Build the support report, copy it to the clipboard, and return it (for a preview/length). */
  copyDiagnostics: () => invoke<string>("copy_diagnostics"),
  /** Settings › About › Report a problem: GitHub's bug report form, filled in, in the browser. */
  reportProblem: (unclean: boolean) => invoke<void>("report_problem", { unclean }),
  /** This version's last run didn't close normally (once per version; null after). */
  uncleanExit: () => invoke<string | null>("unclean_exit"),
  /** The Bluetooth inventory: what the iPhone exposes to tug (runs it now; privacy-safe). */
  btInventory: () => invoke<BtInventory>("bt_inventory"),
  /** Open tug's log folder in Explorer. */
  openLogsFolder: () => invoke<void>("open_logs_folder"),
  /** Forward an uncaught frontend error to the Rust log (name/message/stack-top only, no bodies). */
  logFrontendError: (kind: string, name: string, message: string, source: string) =>
    invoke<void>("log_frontend_error", { kind, name, message, source }),
  setUnread: (count: number) => invoke<void>("set_unread", { count }),
  openWindowsSettings: (page: "bluetooth" | "network" | "microphone" | "language" | "optionalUpdates" | "apps") => invoke<void>("open_windows_settings", { page }),
  /** Open an http(s) link (a notification's "Open in browser") in the default browser. */
  openUrl: (url: string) => invoke<void>("open_url", { url }),
  /**
   * Delete a conversation (all of it, by sender and address);
   * returns the delete's stamp, which undoes it as `undoAt`.
   */
  setConversationHidden: (senders: [string, string][], addresses: string[], undoAt: number | null) =>
    invoke<number>("set_conversation_hidden", { senders, addresses, undoAt }),
  setWatching: (on: boolean) => invoke<void>("set_watching", { on }),
  /** Check the iPhone's switches now (Sync Contacts is read by asking the phone). */
  checkSwitches: () => invoke<void>("check_switches"),
  setSwitchesVisible: (on: boolean) => invoke<void>("set_switches_visible", { on }),
  /** The phone's apps that only come through when switched on (Settings › Notifications). */
  optionalApps: () => invoke<AppName[]>("optional_apps"),
  appIcon: (appId: string) => invoke<string | null>("app_icon", { appId }),
  appWebsite: (appId: string) => invoke<string | null>("app_website", { appId }),
  /** The album's cover (data URI) from the cache or Apple's catalog; null when there's none or Show album art is off. */
  albumArt: (artist: string, album: string) => invoke<string | null>("album_art", { artist, album }),
  contactPhoto: (key: string) => invoke<string | null>("contact_photo", { key }),
  markRead: (messageIds: number[]) => invoke<void>("mark_read", { messageIds }),
  warmTexts: () => invoke<void>("warm_texts"),
  searchAll: (query: string, limit: number) => invoke<SearchResults>("search_all", { query, limit }),
  getCalls: () => invoke<CallRecord[]>("get_calls"),
  refreshCalls: () => invoke<void>("refresh_calls"),
  /** Over the iPhone's line when it's on this PC, else the older hands-free dialing. */
  dial: (number: string | null) => invoke<void>("dial", { number }),
  /** A pop-up on the desktop, with buttons. */
  showToast: (spec: ToastSpec) => invoke<void>("show_toast", { spec }),
  /** The window is on screen (or not): while it is, the backend checks for screen sharing every 2 s. Returns the answer now. */
  screenShareWatch: (on: boolean) => invoke<ShareState>("screen_share_watch", { on }),
  focusState: () => invoke<FocusState>("focus_state"),
  // --- Tugboat ---
  /** Open Tugboat (a fresh code), or get the session already open. */
  tugboatStart: () => invoke<TugboatStatus>("tugboat_start"),
  tugboatStop: () => invoke<void>("tugboat_stop"),
  tugboatStatus: () => invoke<TugboatStatus>("tugboat_status"),
  /** The QR link on the clipboard, kept out of clipboard history and sync (it carries the secret). */
  tugboatCopyLink: () => invoke<void>("tugboat_copy_link"),
  /** Windows' file picker, then offer what was picked. */
  tugboatPickFiles: () => invoke<TugboatSkipped[]>("tugboat_pick_files"),
  tugboatRemoveOffer: (id: string) => invoke<void>("tugboat_remove_offer", { id }),
  /** Text for the phone to copy (empty clears it). */
  tugboatSendText: (text: string) => invoke<void>("tugboat_send_text", { text }),
  /** "Send clipboard to iPhone": the clipboard as it is now, held for the phone for up to 2 minutes. */
  tugboatSendClipboard: () => invoke<TugboatStatus>("tugboat_send_clipboard"),
  /** Open the Tugboat folder, or select a file Tugboat saved. */
  tugboatOpenFolder: (path: string | null) => invoke<void>("tugboat_open_folder", { path }),
  // --- Developer tools ---
  devtoolsStatus: () => invoke<DevToolsStatus>("devtools_status"),
  /** "Let AI tools use tug". */
  devtoolsSetEnabled: (enabled: boolean) => invoke<DevToolsStatus>("devtools_set_enabled", { enabled }),
  devtoolsSetPermission: (key: string, on: boolean) => invoke<DevToolsStatus>("devtools_set_permission", { key, on }),
  /** A new token: connected AI tools must be restarted. */
  devtoolsRevoke: () => invoke<DevToolsStatus>("devtools_revoke"),
  /** The confirmation card's Send (true) or Don't send. */
  devtoolsConfirm: (id: number, send: boolean) => invoke<void>("devtools_confirm", { id, send }),
  /** Add tug's command folder to (or remove it from) the user's PATH. */
  devtoolsSetOnPath: (on: boolean) => invoke<DevToolsStatus>("devtools_set_on_path", { on }),
  /** The phone screen's setup: what's known, what the phone says when asked, and the owner's choices. */
  phoneLinkStatus: () => invoke<PhoneLinkStatus>("phone_link_status"),
  phoneLinkCheck: () => invoke<PhoneLinkStatus>("phone_link_check"),
  phoneLinkPick: () => invoke<PhoneLinkStatus | null>("phone_link_pick"),
  phoneLinkPickTools: () => invoke<PhoneLinkStatus | null>("phone_link_pick_tools"),
  phoneLinkSetHost: (host: string) => invoke<PhoneLinkStatus>("phone_link_set_host", { host }),
  phoneLinkFind: () => invoke<PhoneLinkStatus>("phone_link_find"),
  /** Pair with the iPhone without a cable. What happens comes as "air-pair" events. */
  airPairStart: () => invoke<void>("air_pair_start"),
  airPairStop: () => invoke<void>("air_pair_stop"),
  // --- Automatic updates (src-tauri/src/updater) ---
  updateStatus: () => invoke<UpdateStatus>("update_status"),
  /** Check for updates now; answers Checking, the outcome comes as `update-status`. */
  updateCheck: () => invoke<UpdateStatus>("update_check"),
  /** Download the release a check found (automatic downloads off). */
  updateDownload: () => invoke<UpdateStatus>("update_download"),
  /** "Download updates automatically". */
  updateSetAuto: (on: boolean) => invoke<UpdateStatus>("update_set_auto", { on }),
  /** Restart now: installs and restarts (this never answers then), or says what has to finish first. */
  updateApply: (resume: string | null) => invoke<UpdateApplyAnswer>("update_apply", { resume }),
  /** The new release's page on GitHub (its notes; the portable download). */
  updateOpenReleasePage: () => invoke<void>("update_open_release_page"),
  /** The screen to come back to after an update restart, once. */
  updateTakeResume: () => invoke<string | null>("update_take_resume"),
  // --- Full message history (an iPhone backup) ---
  /** The newest text of every conversation, so ones older than the recent page still list. */
  conversationHeads: (limit: number) => invoke<SmsMessage[]>("conversation_heads", { limit }),
  /** One conversation's whole history, by its numbers. */
  conversationMessages: (addresses: string[]) => invoke<SmsMessage[]>("conversation_messages", { addresses }),
  attachmentPreview: (id: number) => invoke<AttachmentPreview>("attachment_preview", { id }),
  /** Open a stored photo or video in its default app (usually Photos). */
  openAttachment: (id: number) => invoke<void>("open_attachment", { id }),
  backupList: () => invoke<BackupInfo[]>("backup_list"),
  /** Windows' folder picker; null when nothing was picked. */
  backupPickFolder: () => invoke<BackupInfo | null>("backup_pick_folder"),
  backupStatus: () => invoke<BackupStatus>("backup_status"),
  /** Unlock (with the password for an encrypted backup, used once and never kept) and read it. */
  backupOpen: (id: string, password: string | null) => invoke<void>("backup_open", { id, password }),
  backupImport: (texts: boolean, photos: boolean) => invoke<void>("backup_import", { texts, photos }),
  /** Cancel reading or importing, or close a backup that was read. */
  backupCancel: () => invoke<void>("backup_cancel"),
  backupImported: () => invoke<BackupImported>("backup_imported"),
  /** Remove every text the import added and every photo it copied; resolves with how many texts. */
  backupRemoveImported: () => invoke<number>("backup_remove_imported"),
};

interface EventPayloads {
  "device-status": DeviceStatus;
  "now-playing": NowPlaying;
  "phone-calls": PhoneCalls;
  notification: PhoneNotification;
  "notification-removed": number;
  "app-name": AppName;
  "discovered-devices": DiscoveredDevice[];
  "pairing-request": PairingRequest;
  "pairing-request-closed": null;
  message: SmsMessage;
  /** Ids of texts that were read on the phone. */
  "messages-read": number[];
  contacts: Contact[];
  "text-groups": TextGroup[];
  "group-sending": GroupSending;
  "open-latest-conversation": null;
  /** The part to open, if it is a certain one. */
  "open-settings": SettingsSection | null;
  "open-iphone": null;
  calls: CallRecord[];
  "toast-pressed": ToastPressed;
  /** The type-the-code shortcut was pressed (from Rust, `code_fill`): what happened, never the code. */
  "code-filled": CodeFilled;
  /** What the sign-in window shows changed (from Rust, `sign_in`; sent to that window only). */
  "sign-in": SignIn;
  desktop: DesktopShown;
  /** It goes: `true` is up over the screen's edge. Else what's in it fades, and its first shape goes back into the bar. */
  "desktop-leaves": boolean;
  /** "Note for this call" in the call window. */
  "call-note": null;
  /** How far answering on the phone's screen is (from Rust, `sign_in`; sent to that window only). */
  "sign-in-doing": SignInDoing;
  /** A taskbar jump-list task was clicked (from Rust, `quick_actions`): take what's waiting. */
  "quick-action": null;
  /** Previews started or stopped being hidden because the screen is shared or presented (`share_privacy/`). */
  "screen-share": ShareState;
  "focus-state": FocusState;
  "tugboat-status": TugboatStatus;
  "tugboat-text": TugboatTextArrived;
  /** Files dropped onto tug's window were offered (from Rust): the ones skipped. */
  "tugboat-dropped": TugboatSkipped[];
  /** Something else wanted Drop on, and Windows has to let the phone in first: the Drop page asks. */
  "tugboat-ask-windows": null;
  /** The PC's clipboard reached the phone, or no phone took it within 2 minutes. */
  "tugboat-clip": TugboatClipEvent;
  /** The tray's "Send clipboard to iPhone" (the window sends it, like Ctrl+K). */
  "tugboat-send-clipboard": null;
  "devtools-status": DevToolsStatus;
  "air-pair": AirPairing;
  "pc-audio": PcAudioStatus;
  "voice-status": VoiceStatus;
  "voice-typed": VoiceTyped;
  /** Automatic updates changed (`updater/`). */
  "update-status": UpdateStatus;
  /** A text an AI tool (or `tug text`) wants to send; null once it's answered or gone. */
  "devtools-confirm": DevToolsConfirm | null;
  /** What the owner has to unlock on the phone before Pickup can go on (`phone_link/waiting.rs`), or null. */
  "phone-waiting": string | null;
  /** Calling back goes on on the phone's screen, which takes a moment (`return_call.rs`). */
  "call-back-doing": string;
  /** Bringing in history from an iPhone backup: progress, the scan, the outcome (`backup/`). */
  "backup-import": BackupStatus;
}

export function on<E extends keyof EventPayloads>(
  event: E,
  handler: (payload: EventPayloads[E]) => void,
): Promise<UnlistenFn> {
  return listen<EventPayloads[E]>(event, (e) => handler(e.payload));
}

/** Tauri rejects with the Rust `Err(String)`; normalise anything else. */
export function errorMessage(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return "Something went wrong";
}
