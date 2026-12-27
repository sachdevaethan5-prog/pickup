//! Groups in the database.

use std::collections::HashMap;

use rusqlite::{params, OptionalExtension};

use super::{log, Member, TextGroup};
use crate::backup::clock::Resolver;
use crate::backup::import::phone_time;
use crate::messages::{Direction, Status, StoredMessage, SOURCE_IPHONE_MAP};
use crate::store::{clean_name, HiddenCounts, Result, Store};

/// Texts the owner sent to a group, which go by the phone's screen and not over Bluetooth: no report
/// that comes over Bluetooth is about one of them.
pub const SOURCE_IPHONE_SCREEN: &str = "iphone-screen";

impl Store {
    pub fn text_groups(&self) -> Result<Vec<TextGroup>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id, name FROM text_groups ORDER BY id")?;
        let mut groups = stmt
            .query_map([], |r| {
                Ok(TextGroup {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    title: String::new(),
                    members: Vec::new(),
                })
            })?
            .collect::<Result<Vec<_>>>()?;
        let mut stmt = conn.prepare(
            "SELECT g.who, COALESCE(c.name, (
                        SELECT CASE WHEN COUNT(DISTINCT k.name) = 1 THEN MIN(k.name) END
                        FROM contacts k WHERE k.match_key = match_key(g.who)
                    ), g.who)
             FROM text_group_members g LEFT JOIN contacts c ON c.address = g.who
             WHERE g.group_id = ?1 ORDER BY g.rowid",
        )?;
        for g in &mut groups {
            let members = stmt.query_map([g.id], |r| {
                Ok(Member {
                    who: r.get(0)?,
                    name: r.get(1)?,
                })
            })?;
            g.members = members.collect::<Result<_>>()?;
            let names: Vec<_> = g.members.iter().map(|m| m.name.as_str()).collect();
            g.title = match (&g.name, names.is_empty()) {
                (Some(name), _) => name.clone(),
                (None, true) => "Group".into(),
                (None, false) => format!("Group with {}", names.join("; ")),
            };
        }
        Ok(groups)
    }

    /// The groups the owner or the phone calls that.
    pub fn groups_named(&self, name: &str) -> Result<Vec<i64>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id FROM text_groups WHERE name_key(name) = name_key(?1) ORDER BY id")?;
        let ids = stmt.query_map([name], |r| r.get(0))?;
        ids.collect()
    }

    pub(super) fn new_group(&self, name: Option<&str>, now: i64) -> Result<i64> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO text_groups (name, created_at) VALUES (?1, ?2)",
            params![name.map(clean_name).filter(|n| !n.is_empty()), now],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// The group the phone's log calls `key`, a new one if it's the first time.
    pub(super) fn group_of_key(&self, key: &str, now: i64) -> Result<i64> {
        let known = self
            .conn()
            .query_row("SELECT group_id FROM text_group_keys WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?;
        if let Some(group) = known {
            return Ok(group);
        }
        let group = self.new_group(None, now)?;
        self.conn().execute(
            "INSERT INTO text_group_keys (key, group_id) VALUES (?1, ?2)",
            params![key, group],
        )?;
        Ok(group)
    }

    /// Whose key is whose.
    pub(super) fn sender_keys(&self) -> Result<HashMap<String, String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT key, address FROM text_sender_keys")?;
        let keys = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        keys.collect()
    }

    pub(super) fn learn_sender_key(&self, key: &str, address: &str) -> Result<()> {
        self.conn().execute(
            "INSERT INTO text_sender_keys (key, address) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET address = excluded.address",
            params![key, address],
        )?;
        Ok(())
    }

    /// The Bluetooth texts stored since then: id, sender, the phone's time, and when.
    pub(super) fn texts_since(&self, since: i64, zone: Resolver) -> Result<Vec<log::Text>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, address, sent_at, received_at FROM messages
             WHERE source = ?1 AND direction = 'in' AND address <> '' AND received_at > ?2",
        )?;
        let texts = stmt.query_map(params![SOURCE_IPHONE_MAP, since], |r| {
            let (sent_at, stored): (Option<String>, i64) = (r.get(2)?, r.get(3)?);
            Ok(log::Text {
                id: r.get(0)?,
                address: r.get(1)?,
                at: phone_time(sent_at.as_deref(), zone).unwrap_or(stored),
                stored,
            })
        })?;
        texts.collect()
    }

    /// Everything these people wrote, in groups too.
    pub(super) fn texts_of(&self, addresses: &[String]) -> Result<Vec<StoredMessage>> {
        let ids: Vec<i64> = {
            let conn = self.conn();
            let mut stmt = conn.prepare(
                "SELECT id FROM messages WHERE direction = 'in' AND hidden_at IS NULL
                   AND address IN (SELECT value FROM json_each(?1))",
            )?;
            let addresses = serde_json::to_string(addresses).expect("addresses serialize");
            let ids = stmt.query_map([addresses], |r| r.get(0))?;
            ids.collect::<Result<_>>()?
        };
        ids.into_iter().filter_map(|id| self.message(id).transpose()).collect()
    }

    /// Put a text in a group, or back with its sender. Whether that changed anything.
    pub(super) fn move_text(&self, id: i64, group: Option<i64>) -> Result<bool> {
        let conn = self.conn();
        let n = conn.execute(
            "UPDATE messages SET group_id = ?2 WHERE id = ?1 AND direction = 'in' AND group_id IS NOT ?2",
            params![id, group],
        )?;
        let address: Option<String> = conn
            .query_row("SELECT address FROM messages WHERE id = ?1", [id], |r| r.get(0))
            .optional()?;
        drop(conn);
        if let (Some(group), Some(address)) = (group, address) {
            self.add_member(group, &address)?;
        }
        Ok(n > 0)
    }

    /// `who` is a number or email, or a name. A name goes once that contact's number is known.
    pub(super) fn add_member(&self, group: i64, who: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let same = "SELECT 1 FROM contacts c WHERE name_key(c.name) = name_key(?2)
                      AND c.address IN (SELECT who FROM text_group_members WHERE group_id = ?1)";
        tx.execute(
            &format!(
                "INSERT OR IGNORE INTO text_group_members (group_id, who) SELECT ?1, ?2 WHERE NOT EXISTS ({same})"
            ),
            params![group, who],
        )?;
        tx.execute(
            "DELETE FROM text_group_members WHERE group_id = ?1 AND who <> ?2
               AND name_key(who) IN (SELECT name_key(name) FROM contacts WHERE address = ?2)",
            params![group, who],
        )?;
        tx.commit()
    }

    /// Name a group as it's called in Messages. With `together` it becomes one with the group that has
    /// that name already. The id it has from now on, or nothing when there is one and `together` is off.
    pub fn name_group(&self, group: i64, name: &str, together: bool) -> Result<Option<i64>> {
        let others: Vec<i64> = self.groups_named(name)?.into_iter().filter(|id| *id != group).collect();
        let mut conn = self.conn();
        let Some(&into) = others.first() else {
            conn.execute(
                "UPDATE text_groups SET name = ?2 WHERE id = ?1",
                params![group, clean_name(name)],
            )?;
            return Ok(Some(group));
        };
        if !together {
            return Ok(None);
        }
        let tx = conn.transaction()?;
        for sql in [
            "UPDATE messages SET group_id = ?2 WHERE group_id = ?1",
            "UPDATE text_group_keys SET group_id = ?2 WHERE group_id = ?1",
            "UPDATE OR IGNORE text_group_members SET group_id = ?2 WHERE group_id = ?1",
        ] {
            tx.execute(sql, [group, into])?;
        }
        tx.execute("DELETE FROM text_group_members WHERE group_id = ?1", [group])?;
        tx.execute("DELETE FROM text_groups WHERE id = ?1", [group])?;
        tx.commit()?;
        Ok(Some(into))
    }

    /// `Store::set_conversation_hidden` for a group.
    pub fn set_group_hidden(&self, group: i64, at: i64, hidden: bool) -> Result<HiddenCounts> {
        let sql = match hidden {
            true => {
                "UPDATE messages SET hidden_at = ?2 WHERE group_id = ?1 AND hidden_at IS NULL AND received_at <= ?2"
            }
            false => "UPDATE messages SET hidden_at = NULL WHERE group_id = ?1 AND hidden_at = ?2",
        };
        // The phone's own notifications for them, should any have come: they'd be left with their sender.
        let theirs = match hidden {
            true => {
                "UPDATE notifications SET hidden_at = ?2
                 WHERE app_id = 'com.apple.MobileSMS' AND hidden_at IS NULL AND EXISTS (
                     SELECT 1 FROM messages m WHERE m.group_id = ?1 AND m.hidden_at = ?2 AND m.direction = 'in'
                       AND m.body = notifications.message AND abs(m.received_at - notifications.received_at) < 600000)"
            }
            false => {
                "UPDATE notifications SET hidden_at = NULL
                 WHERE app_id = 'com.apple.MobileSMS' AND hidden_at = ?2 AND ?1 = ?1"
            }
        };
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let texts = tx.execute(sql, [group, at])?;
        let notifications = tx.execute(theirs, [group, at])?;
        tx.commit()?;
        Ok(HiddenCounts { texts, notifications })
    }

    /// The owner's own text to a group, before it's sent.
    pub(super) fn insert_to_group(&self, group: i64, body: &str, at: i64) -> Result<StoredMessage> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO messages (source, direction, address, body, received_at, status, group_id)
             VALUES (?1, ?2, '', ?3, ?4, ?5, ?6)",
            params![
                SOURCE_IPHONE_SCREEN,
                Direction::Out.as_str(),
                body,
                at,
                Status::Pending.as_str(),
                group
            ],
        )?;
        let id = conn.last_insert_rowid();
        drop(conn);
        self.message(id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)
    }

    /// The owner took a text to a group back before anything of it was on the phone: it never was.
    pub(super) fn take_back(&self, message: i64) -> Result<()> {
        let sql = "DELETE FROM messages WHERE id = ?1 AND source = ?2 AND status = ?3";
        let unsent = params![message, SOURCE_IPHONE_SCREEN, Status::Pending.as_str()];
        self.conn().execute(sql, unsent).map(|_| ())
    }
}
