//! `communication-hearing 'Login.{ <Place> «<homeserver URL>» «<passphrase entry>» }'`.

use std::{fs, path::Path, time::Duration};

use communication_commander::OneShot;
use matrix_sdk::Client;
use messenger_core::memory::Since;

use crate::{
    DEVICE_DISPLAY_NAME, encryption_settings, log,
    saved::{Saved, now_milliseconds},
    secret::SecretEntry,
    state::HearingDirectory,
    stop::Stop,
};

/// How long a login waits for the living to complete the SSO page.
const SSO_WAIT: Duration = Duration::from_secs(15 * 60);

/// The legacy SSO login of the matrix-sdk. No browser is opened: the SSO URL
/// is written to `<state>/hearing/sso-url` and the login waits for the
/// redirect on the sdk's local server.
pub async fn login(state: &Path, homeserver: &str, entry: &SecretEntry) -> Result<(), Stop> {
    let directory = HearingDirectory::new(state);
    refuse_what_stands(&directory)?;
    let passphrase = entry.read().map_err(Stop::failed)?;
    directory.prepare().map_err(|error| Stop::failed(format!("making the hearing directory: {error}")))?;
    let begun = now_milliseconds();
    let outcome = log_in(&directory, &OneShot::new(state), homeserver, entry, passphrase.reveal(), begun).await;
    let _ = fs::remove_file(directory.sso_url_path());
    match &outcome {
        Ok(()) => {}
        // What a failed login left in the store is this run's own, since the
        // run refused to begin where one stood.
        // The session file is written last, so none stands from a failed
        // run; removing it is only certainty.
        Err(_) => {
            let _ = fs::remove_dir_all(directory.store_path());
            let _ = fs::remove_file(directory.session_path());
        }
    }
    directory.harden().map_err(|error| Stop::failed(format!("setting modes: {error}")))?;
    outcome
}

fn refuse_what_stands(directory: &HearingDirectory) -> Result<(), Stop> {
    if directory.session_path().exists() {
        return Err(Stop::Usage(format!(
            "a session already stands at {}: remove it deliberately to log in again",
            directory.session_path().display()
        )));
    }
    let store = directory.store_path();
    let stands = match fs::read_dir(&store) {
        Ok(mut entries) => entries.next().is_some(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => store.exists(),
    };
    if stands {
        return Err(Stop::Usage(format!(
            "a store already stands at {}: remove it deliberately to log in again",
            store.display()
        )));
    }
    Ok(())
}

async fn log_in(
    directory: &HearingDirectory,
    one_shot: &OneShot,
    homeserver: &str,
    entry: &SecretEntry,
    passphrase: &str,
    begun: u64,
) -> Result<(), Stop> {
    let client = Client::builder()
        .homeserver_url(homeserver)
        .sqlite_store(directory.store_path(), Some(passphrase))
        .with_encryption_settings(encryption_settings())
        .build()
        .await
        .map_err(|error| Stop::failed(format!("building the client: {error}")))?;
    let sso_url_path = directory.sso_url_path();
    let announced = sso_url_path.clone();
    let waiting = client
        .matrix_auth()
        .login_sso(move |url| async move {
            HearingDirectory::write_private(&announced, url.as_bytes())?;
            log(format!(
                "waiting for the SSO redirect; open the URL in {}",
                announced.display()
            ));
            Ok(())
        })
        .initial_device_display_name(DEVICE_DISPLAY_NAME)
        .send();
    let response = tokio::time::timeout(SSO_WAIT, waiting)
        .await
        .map_err(|_| Stop::Failed("the SSO redirect did not come in time".to_owned()))?
        .map_err(|error| Stop::of_matrix("the SSO login", &error))?;
    let session = client
        .matrix_auth()
        .session()
        .ok_or_else(|| Stop::Failed("the login left no session".to_owned()))?;
    // The login time first and the session last: a session file stands only
    // where everything the listener needs stands beside it. Where either is
    // not written, the device the homeserver made is logged out again, so a
    // failed login leaves no device behind.
    // The login's time is what the Nexus remembers of hearing: in the Memory.
    let kept = one_shot
        .begin_hearing(Since(i64::try_from(begun).unwrap_or(i64::MAX)))
        .map_err(|fault| Stop::failed(format!("remembering the login time: {fault}")))
        .and_then(|()| {
            Saved {
                homeserver: homeserver.to_owned(),
                passphrase_entry: entry_name(entry),
                session,
            }
            .save(directory)
            .map_err(|error| Stop::failed(format!("saving the session: {error}")))
        });
    if let Err(stop) = kept {
        if let Err(error) = client.logout().await {
            log(format!("the new device {} was not logged out: {error}", response.device_id));
        }
        return Err(stop);
    }
    log(format!(
        "logged in as {} on device {} ({DEVICE_DISPLAY_NAME})",
        response.user_id, response.device_id
    ));
    Ok(())
}

fn entry_name(entry: &SecretEntry) -> String {
    entry.entry().to_owned()
}
