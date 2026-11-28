//! `listen --once` ends: once its handlers are removed, the channel they send
//! down closes, and the drain that follows the one sync returns. No network:
//! the client is built against an address it never reaches.

use std::time::Duration;

use communication_hearing::listen::Handlers;
use matrix_sdk::{Client, ruma::room_id};

#[tokio::test]
async fn the_channel_closes_once_the_handlers_are_removed() {
    let client = Client::builder()
        .homeserver_url("http://127.0.0.1:9")
        .build()
        .await
        .unwrap();
    let (handlers, mut receiver) = Handlers::install(&client, &room_id!("!room:example.org").to_owned());
    handlers.remove(&client);
    let ended = tokio::time::timeout(Duration::from_secs(5), receiver.recv()).await;
    assert!(matches!(ended, Ok(None)), "the channel stayed open after the handlers were removed");
}
