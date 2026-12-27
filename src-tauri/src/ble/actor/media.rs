//! AMS media controls and the Battery Service.

use tokio::task::AbortHandle;

use super::*;

/// What the phone offers beside notifications. It's set up after them on a task of its own, so a
/// sign-in code never waits for the music. One GATT operation at a time, next to the actor's own.
pub(super) struct Extras {
    pub(super) shared: Arc<Shared>,
    pub(super) tx: UnboundedSender<Event>,
    pub(super) device: BluetoothLEDevice,
    pub(super) gen: u64,
}

/// What that task has to say, stamped like every event of the subscription.
pub(super) enum Extra {
    Media(Result<Media, BleError>),
    Battery(Result<Battery, BleError>),
    Done,
}

/// The task while it runs. Dropping it stops the task there, so nothing more is asked of a link
/// that's gone, and nothing more comes from it.
pub(super) struct FollowUp {
    task: AbortHandle,
    /// The first one on this subscription, not a retry of what was missing.
    pub(super) first: bool,
}

impl FollowUp {
    pub(super) fn start(first: bool, work: impl std::future::Future<Output = ()> + 'static) -> Self {
        let task = tokio::task::spawn_local(work).abort_handle();
        Self { task, first }
    }
}

impl Drop for FollowUp {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Extras {
    /// `remembered`: where Windows remembers them first, like notifications.
    pub(super) async fn set_up(self, remembered: bool, media: bool, battery: bool) {
        let say = |extra| {
            let _ = self.tx.send(Event::Extra { gen: self.gen, extra });
        };
        // Worth asking the phone itself: the cached way failed, and not because the link is gone.
        fn stale<T>(r: &Result<T, BleError>) -> bool {
            r.as_ref().is_err_and(|e| !e.link_is_dead())
        }
        let mode = if remembered {
            BluetoothCacheMode::Cached
        } else {
            BluetoothCacheMode::Uncached
        };
        let mut gone = false;
        if media {
            let mut found = self.media(mode).await;
            if remembered && stale(&found) {
                found = self.media(BluetoothCacheMode::Uncached).await;
            }
            gone = found.as_ref().is_err_and(BleError::link_is_dead);
            let attribute = found.as_ref().ok().and_then(|m| m.entity_attribute.clone());
            // The controls work from here on; what's playing comes in while it's read.
            say(Extra::Media(found));
            if let Some(attribute) = attribute {
                self.read_current_media(&attribute).await;
            }
        }
        // Carrying on over a dead link only waits out more timeouts.
        if battery && !gone {
            let mut found = self.battery(mode).await;
            if remembered && stale(&found) {
                found = self.battery(BluetoothCacheMode::Uncached).await;
            }
            say(Extra::Battery(found));
        }
        say(Extra::Done);
    }

    async fn media(&self, mode: BluetoothCacheMode) -> Result<Media, BleError> {
        let (device, gen) = (&self.device, self.gen);
        let svc = winrt::service(device, guid(ams::SERVICE), mode)
            .await?
            .ok_or(BleError::NotFound("Media service (AMS)"))?;
        let remote = winrt::characteristic(&svc, guid(ams::REMOTE_COMMAND), "AMS remote command", mode).await?;
        let entity = winrt::characteristic(&svc, guid(ams::ENTITY_UPDATE), "AMS entity update", mode).await?;
        // If anything below fails, these drop and their handlers go with them, so the
        // periodic retry can't stack duplicates.
        let tx = self.tx.clone();
        let remote_updates = winrt::subscribe(&remote, move |data| {
            let _ = tx.send(Event::MediaCommands { gen, data });
        })
        .await?;
        let tx = self.tx.clone();
        let entity_updates = winrt::subscribe(&entity, move |data| {
            let _ = tx.send(Event::MediaEntity { gen, data });
        })
        .await?;
        // One entity per write (the spec's rule). The queue only feeds the loop button, so
        // a refused queue registration is logged and media carries on without it.
        for registration in ams::registrations() {
            let name = ams::entity_name(registration[0]);
            match winrt::write(&entity, &registration).await {
                Ok(()) => log::debug!("AMS registered for {name} attributes {:?}", &registration[1..]),
                Err(e) => {
                    log::warn!(
                        "AMS registration for {name} {registration:?} failed: {}",
                        describe_error(&e)
                    );
                    if !ams::registration_is_optional(&registration) {
                        return Err(e);
                    }
                }
            }
        }
        let attribute =
            match winrt::characteristic(&svc, guid(ams::ENTITY_ATTRIBUTE), "AMS entity attribute", mode).await {
                Ok(c) => Some(c),
                Err(e) => {
                    log::info!("AMS current values unavailable: {e}");
                    None
                }
            };
        Ok(Media {
            _service: svc,
            remote_command: remote,
            entity_attribute: attribute,
            _remote_updates: remote_updates,
            _entity_update: entity_updates,
        })
    }

    /// Pick up whatever is already playing. The spec says registering sends the current
    /// values too, but reading them is cheap insurance against a missed first notification.
    async fn read_current_media(&self, attr: &GattCharacteristic) {
        for [entity, attribute] in ams::current_value_queries() {
            match read_attribute(attr, entity, attribute).await {
                Ok(value) => {
                    log::debug!(
                        "AMS read {} = {}",
                        ams::attribute_name(entity, attribute),
                        ams::loggable_value(entity, attribute, &value)
                    );
                    self.shared
                        .update_now_playing(|np| np.apply_attribute(entity, attribute, &value, now_ms()));
                }
                Err(e) => log::debug!(
                    "AMS read {} failed: {}",
                    ams::attribute_name(entity, attribute),
                    describe_error(&e)
                ),
            }
        }
        log::info!("AMS current values read");
    }

    async fn battery(&self, mode: BluetoothCacheMode) -> Result<Battery, BleError> {
        let (device, gen) = (&self.device, self.gen);
        let svc = winrt::service(device, winrt::sig_uuid(BATTERY_SERVICE), mode)
            .await?
            .ok_or(BleError::NotFound("Battery service"))?;
        let level = winrt::characteristic(&svc, winrt::sig_uuid(BATTERY_LEVEL), "battery level", mode).await?;
        let initial = winrt::read(&level).await?;
        let _ = self.tx.send(Event::Battery { gen, data: initial });
        let tx = self.tx.clone();
        let updates = winrt::subscribe(&level, move |data| {
            let _ = tx.send(Event::Battery { gen, data });
        })
        .await
        .map_err(|e| log::info!("battery notifications unavailable, showing last read value: {e}"))
        .ok();
        Ok(Battery {
            _service: svc,
            _level: updates,
        })
    }
}

impl Actor {
    /// Set up the music and the battery beside everything else, whichever of them is missing.
    pub(super) fn start_extras(&mut self, first: bool, remembered: bool) {
        let Some(link) = self.link.as_mut() else { return };
        let (media, battery) = (link.media.is_none(), link._battery.is_none());
        let extras = Extras {
            shared: self.shared.clone(),
            tx: self.tx.clone(),
            device: link.device.clone(),
            gen: link.sub_gen,
        };
        link.extras = Some(FollowUp::start(first, extras.set_up(remembered, media, battery)));
    }

    pub(super) async fn on_extra(&mut self, extra: Extra) {
        // Already on its way when the task was stopped: what it found went with the link.
        let Some(link) = self.link.as_mut().filter(|l| l.extras.is_some()) else {
            return;
        };
        let first = link.extras.as_ref().is_some_and(|f| f.first);
        let level = if first { log::Level::Info } else { log::Level::Debug };
        let failed = match extra {
            Extra::Media(Ok(media)) => {
                link.media = Some(media);
                if !first {
                    log::info!("media service connected on retry");
                }
                self.shared.update_status(|s| s.services.media = true);
                return;
            }
            Extra::Battery(Ok(battery)) => {
                link._battery = Some(battery);
                if !first {
                    log::info!("battery service connected on retry");
                }
                self.shared.update_status(|s| s.services.battery = true);
                return;
            }
            Extra::Done => {
                link.extras = None;
                if first {
                    log::info!(
                        "iPhone services ready in {:.1} s: notifications, media={}, battery={}",
                        link.asked_at.elapsed().as_secs_f32(),
                        link.media.is_some(),
                        link._battery.is_some()
                    );
                }
                return;
            }
            Extra::Media(Err(e)) => {
                log::log!(level, "AMS unavailable: {e}");
                e
            }
            Extra::Battery(Err(e)) => {
                log::log!(level, "Battery Service unavailable: {e}");
                e
            }
        };
        // Optional, so notifications carry on and it's tried again later, unless the link itself is
        // gone (seen after a wake). One that Windows says is down is handled there.
        if failed.link_is_dead() && link.connected && !self.on_closed(&failed) {
            let check = self.wake_check().await;
            if !link_policy::keep_link_after_wake(true, true, check) {
                self.relink(&format!("the iPhone link stopped answering ({check:?})"));
            }
        }
    }

    /// One Entity Update notification. A truncated value (a long title) is read in full
    /// through Entity Attribute, as the spec intends; the cut value is the fallback.
    pub(super) async fn on_media_entity(&mut self, data: &[u8]) {
        let Some(update) = ams::EntityUpdate::parse(data) else {
            return log::debug!("AMS update too short to decode: {data:02X?}");
        };
        log::debug!("AMS update {update}");
        // No extra read while a stalled adapter settles: the cut value will do.
        let attr = self
            .link
            .as_ref()
            .filter(|_| !self.wedged())
            .and_then(|l| l.media.as_ref())
            .and_then(|m| m.entity_attribute.clone());
        let full = match (update.truncated, attr) {
            (true, Some(attr)) => {
                let read = read_attribute(&attr, update.entity, update.attribute).await;
                self.note_gatt(&read);
                match read {
                    Ok(value) => Some(value),
                    Err(e) => {
                        log::debug!(
                            "AMS full value of {} unavailable: {}",
                            ams::attribute_name(update.entity, update.attribute),
                            describe_error(&e)
                        );
                        None
                    }
                }
            }
            _ => None,
        };
        let value = full.as_deref().unwrap_or(update.value);
        self.shared
            .update_now_playing(|np| np.apply_attribute(update.entity, update.attribute, value, now_ms()));
    }

    /// The player's supported commands. iOS sends this only when the list changes (a new
    /// player, or the player enabling/disabling a command), so each one is worth a line.
    pub(super) fn on_media_commands(&self, data: &[u8]) {
        crate::bt_inventory::record_ams_commands(data);
        self.shared.update_now_playing(|np| {
            log::info!(
                "AMS supported commands (player {:?}): {} raw {data:?}",
                np.player.as_deref().unwrap_or("?"),
                ams::describe_commands(data)
            );
            np.apply_available_commands(data)
        });
    }

    /// Write one Remote Command. A successful write only means iOS handed it to the player,
    /// not that the player acted on it, so the log notes whether the player listed it.
    pub(super) async fn send_media_command(
        &mut self,
        command: ams::RemoteCommand,
        requested_at: std::time::Instant,
        report_repeat: bool,
    ) -> Result<(), String> {
        // One press, one command: a repeat that queued behind the previous write is the same press.
        if !self.media_gate.admit(command, requested_at) {
            log::debug!(
                "dropped duplicate AMS command {} (pressed again before the last one went through)",
                command.as_str()
            );
            return if report_repeat {
                Err(ams::REPEAT_IGNORED.into())
            } else {
                Ok(())
            };
        }
        let np = self.shared.now_playing();
        let waited = requested_at.elapsed();
        let context = format!(
            "player {:?}, listed as supported: {}, repeat now: {:?}, waited {} ms",
            np.player.as_deref().unwrap_or("?"),
            if np.available.is_empty() {
                "not yet known".to_string()
            } else {
                np.lists(command).to_string()
            },
            np.repeat,
            waited.as_millis()
        );
        if self.wedged() {
            log::info!(
                "AMS command {} not sent: reconnecting after a Bluetooth stall",
                command.as_str()
            );
            return Err(RECONNECTING.into());
        }
        let Some(media) = self.link.as_ref().and_then(|l| l.media.as_ref()) else {
            log::info!(
                "AMS command {} not sent: media not set up ({context})",
                command.as_str()
            );
            return Err("Media controls aren't available right now".into());
        };
        let ch = media.remote_command.clone();
        let result = winrt::write(&ch, &[command.id()]).await;
        if self.note_gatt(&result) {
            return Err(RECONNECTING.into());
        }
        match result {
            Ok(()) => {
                self.media_gate.sent(command, std::time::Instant::now());
                log::info!(
                    "AMS command {} ({}) sent: ok ({context})",
                    command.as_str(),
                    command.id()
                );
                Ok(())
            }
            Err(e) => {
                log::info!(
                    "AMS command {} ({}) sent: error {} ({context})",
                    command.as_str(),
                    command.id(),
                    describe_error(&e)
                );
                if self.on_closed(&e) {
                    return Err(RECONNECTING.into());
                }
                Err(e.to_string())
            }
        }
    }
}

/// Entity Attribute: select the pair, then read its full value. Holds the AMS turn across the
/// pair, so the inventory's own pairs (`inventory::ams_read`) can't interleave with it.
async fn read_attribute(attr: &GattCharacteristic, entity: u8, attribute: u8) -> Result<Vec<u8>, BleError> {
    let _turn = super::inventory::AMS_ATTRIBUTE_TURN.lock().await;
    winrt::write(attr, &[entity, attribute]).await?;
    winrt::read(attr).await
}

/// An error with its ATT code spelled out (and named, for the AMS-specific ones), for the log.
fn describe_error(e: &BleError) -> String {
    match e.att_code() {
        Some(code) => match ams::error_name(code) {
            Some(name) => format!("ATT 0x{code:02X} {name}: {e}"),
            None => format!("ATT 0x{code:02X}: {e}"),
        },
        None => format!("{e} (no ATT code)"),
    }
}
