//! rcheevos builds each request to the RetroAchievements server; this sends it, on a thread of
//! its own so that the game's tick never waits for the network, and hands the answer back.

use std::time::Duration;

use crate::ffi::RC_API_SERVER_RESPONSE_RETRYABLE_CLIENT_ERROR;

/// How long a request may take. rcheevos asks again, later, for an unlock that did not go through.
const CONNECT: Duration = Duration::from_secs(15);
const WHOLE: Duration = Duration::from_secs(30);
/// The largest answer accepted: the achievement set of a game is a few hundred KB.
const MAX_BODY: u64 = 16 << 20;

/// What came back: the HTTP status and the body, or no answer at all
/// (`RC_API_SERVER_RESPONSE_RETRYABLE_CLIENT_ERROR`, which rcheevos retries).
pub struct Answer {
    pub status: i32,
    pub body: Vec<u8>,
}

/// Sends a request as rcheevos built it: a POST when it has form data, else a GET. Only `https`
/// is used, and the server's own status is passed on, so that rcheevos reads its error messages.
pub fn send(url: &str, post: Option<(&str, &str)>, user_agent: &str) -> Answer {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT))
        .timeout_global(Some(WHOLE))
        .user_agent(user_agent)
        .build()
        .into();
    let response = match post {
        Some((body, content_type)) => agent.post(url).content_type(content_type).send(body),
        None => agent.get(url).call(),
    };
    let no_answer = Answer {
        status: RC_API_SERVER_RESPONSE_RETRYABLE_CLIENT_ERROR,
        body: Vec::new(),
    };
    let Ok(mut response) = response else {
        return no_answer;
    };
    let status = i32::from(response.status().as_u16());
    match response
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_vec()
    {
        Ok(body) => Answer { status, body },
        Err(_) => no_answer,
    }
}
