//! The part of rcheevos' `rc_client.h` (v12.5.0) that FaceShip uses, by hand: the structs are
//! only read, through pointers rcheevos gives, so each holds its fields up to the last one used.

#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_void};

#[repr(C)]
pub struct rc_client_t {
    _opaque: [u8; 0],
}

#[repr(C)]
pub struct rc_client_async_handle_t {
    _opaque: [u8; 0],
}

/// `rc_api_request_t`: the buffer that follows is rcheevos' own.
#[repr(C)]
pub struct rc_api_request_t {
    pub url: *const c_char,
    pub post_data: *const c_char,
    pub content_type: *const c_char,
}

#[repr(C)]
pub struct rc_api_server_response_t {
    pub body: *const c_char,
    pub body_length: usize,
    pub http_status_code: c_int,
}

/// No answer came, and asking again may get one.
pub const RC_API_SERVER_RESPONSE_RETRYABLE_CLIENT_ERROR: c_int = -2;

#[repr(C)]
pub struct rc_client_user_t {
    pub display_name: *const c_char,
    pub username: *const c_char,
    pub token: *const c_char,
    pub score: u32,
    pub score_softcore: u32,
}

#[repr(C)]
pub struct rc_client_game_t {
    pub id: u32,
    pub console_id: u32,
    pub title: *const c_char,
    pub hash: *const c_char,
}

#[repr(C)]
pub struct rc_client_user_game_summary_t {
    pub num_core_achievements: u32,
    pub num_unofficial_achievements: u32,
    pub num_unlocked_achievements: u32,
    pub num_unsupported_achievements: u32,
    pub points_core: u32,
    pub points_unlocked: u32,
    /// `time_t`: 64 bits on every system FaceShip builds for (x64 Windows, x86-64 Linux, arm64 macOS).
    pub beaten_time: i64,
    pub completed_time: i64,
}

#[repr(C)]
pub struct rc_client_achievement_t {
    pub title: *const c_char,
    pub description: *const c_char,
    pub badge_name: [c_char; 8],
    pub measured_progress: [c_char; 24],
    pub measured_percent: f32,
    pub id: u32,
    pub points: u32,
}

#[repr(C)]
pub struct rc_client_server_error_t {
    pub error_message: *const c_char,
    pub api: *const c_char,
    pub result: c_int,
    pub related_id: u32,
}

#[repr(C)]
pub struct rc_client_event_t {
    pub kind: u32,
    pub achievement: *const rc_client_achievement_t,
    pub leaderboard: *const c_void,
    pub leaderboard_tracker: *const c_void,
    pub leaderboard_scoreboard: *const c_void,
    pub server_error: *const rc_client_server_error_t,
    pub subset: *const c_void,
}

pub const RC_CLIENT_EVENT_ACHIEVEMENT_TRIGGERED: u32 = 1;
pub const RC_CLIENT_EVENT_ACHIEVEMENT_PROGRESS_INDICATOR_SHOW: u32 = 7;
pub const RC_CLIENT_EVENT_ACHIEVEMENT_PROGRESS_INDICATOR_UPDATE: u32 = 9;
pub const RC_CLIENT_EVENT_GAME_COMPLETED: u32 = 15;
pub const RC_CLIENT_EVENT_SERVER_ERROR: u32 = 16;
pub const RC_CLIENT_EVENT_DISCONNECTED: u32 = 17;
pub const RC_CLIENT_EVENT_RECONNECTED: u32 = 18;

pub const RC_OK: c_int = 0;
pub const RC_CLIENT_LOG_LEVEL_INFO: c_int = 3;

pub type rc_client_read_memory_func_t = unsafe extern "C" fn(
    address: u32,
    buffer: *mut u8,
    num_bytes: u32,
    client: *mut rc_client_t,
) -> u32;
pub type rc_client_server_callback_t =
    unsafe extern "C" fn(response: *const rc_api_server_response_t, callback_data: *mut c_void);
pub type rc_client_server_call_t = unsafe extern "C" fn(
    request: *const rc_api_request_t,
    callback: rc_client_server_callback_t,
    callback_data: *mut c_void,
    client: *mut rc_client_t,
);
pub type rc_client_callback_t = unsafe extern "C" fn(
    result: c_int,
    error_message: *const c_char,
    client: *mut rc_client_t,
    userdata: *mut c_void,
);
pub type rc_client_message_callback_t =
    unsafe extern "C" fn(message: *const c_char, client: *const rc_client_t);
pub type rc_client_event_handler_t =
    unsafe extern "C" fn(event: *const rc_client_event_t, client: *mut rc_client_t);

unsafe extern "C" {
    pub fn rc_client_create(
        read_memory: rc_client_read_memory_func_t,
        server_call: rc_client_server_call_t,
    ) -> *mut rc_client_t;
    pub fn rc_client_destroy(client: *mut rc_client_t);
    pub fn rc_client_set_hardcore_enabled(client: *mut rc_client_t, enabled: c_int);
    pub fn rc_client_set_userdata(client: *mut rc_client_t, userdata: *mut c_void);
    pub fn rc_client_get_userdata(client: *const rc_client_t) -> *mut c_void;
    pub fn rc_client_get_user_agent_clause(
        client: *mut rc_client_t,
        buffer: *mut c_char,
        size: usize,
    ) -> usize;
    pub fn rc_client_enable_logging(
        client: *mut rc_client_t,
        level: c_int,
        callback: rc_client_message_callback_t,
    );
    pub fn rc_client_set_event_handler(
        client: *mut rc_client_t,
        handler: rc_client_event_handler_t,
    );
    pub fn rc_client_begin_login_with_password(
        client: *mut rc_client_t,
        username: *const c_char,
        password: *const c_char,
        callback: rc_client_callback_t,
        userdata: *mut c_void,
    ) -> *mut rc_client_async_handle_t;
    pub fn rc_client_begin_login_with_token(
        client: *mut rc_client_t,
        username: *const c_char,
        token: *const c_char,
        callback: rc_client_callback_t,
        userdata: *mut c_void,
    ) -> *mut rc_client_async_handle_t;
    pub fn rc_client_get_user_info(client: *const rc_client_t) -> *const rc_client_user_t;
    pub fn rc_client_begin_load_game(
        client: *mut rc_client_t,
        hash: *const c_char,
        callback: rc_client_callback_t,
        userdata: *mut c_void,
    ) -> *mut rc_client_async_handle_t;
    pub fn rc_client_get_game_info(client: *const rc_client_t) -> *const rc_client_game_t;
    pub fn rc_client_get_user_game_summary(
        client: *const rc_client_t,
        summary: *mut rc_client_user_game_summary_t,
    );
    pub fn rc_client_do_frame(client: *mut rc_client_t);
    pub fn rc_client_idle(client: *mut rc_client_t);
    pub fn rc_client_reset(client: *mut rc_client_t);
    pub fn rc_client_get_rich_presence_message(client: *mut rc_client_t, buffer: *mut c_char, size: usize) -> usize;
}
