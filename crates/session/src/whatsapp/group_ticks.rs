//! A group's member list, for the ticks of our messages in it.
//!
//! The store counts receipts against the list the library saves when it sends
//! to a group. There is none for a message sent from the phone, nor after
//! somebody joined or left a group the library had not loaded, so this has the
//! library fetch one and tells the store.

use std::sync::Arc;

use log::{debug, warn};
use whatsapp_rust::client::Client;
use whatsapp_rust::wacore_binary::jid::Jid;

use crate::exec::{sleep, spawn};
use crate::names::NameBook;

/// How long a group whose list could not be fetched is left alone.
const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(60);

/// Fetch the member list of `group` unless one is saved already.
pub(super) fn ensure_members(client: &Arc<Client>, names: &Arc<NameBook>, group: &Jid) {
    let group = group.to_non_ad();
    let key = group.to_string();
    if !names.begin_member_list(&key) {
        return;
    }
    let (client, names) = (Arc::clone(client), Arc::clone(names));
    spawn(async move {
        if !fetch(&client, &names, &group, &key).await {
            sleep(RETRY_AFTER).await;
        }
        names.member_list_done(&key);
    });
}

/// Whether the group has a list now.
async fn fetch(client: &Arc<Client>, names: &NameBook, group: &Jid, key: &str) -> bool {
    let saved = client
        .persistence_manager()
        .backend()
        .get_group_metadata(key)
        .await;
    if matches!(saved, Ok(Some(_))) {
        return true;
    }
    let _lane = names.member_list_lane.lock().await;
    if let Err(error) = client.groups().routing_info(group).await {
        debug!("a group's ticks wait for its member list: {error}");
        return false;
    }
    if let Some(store) = names.chat_store()
        && let Err(error) = store.group_members_known(group)
    {
        warn!("could not settle a group's ticks: {error}");
    }
    true
}
