#[cfg(mobile)]
pub mod android_bridge;
pub mod bilibili_qr;
pub mod verify;
pub mod webview;

pub use bilibili_qr::{
    generate_bilibili_qr, poll_bilibili_qr_raw, BilibiliQrPollOutcome, BilibiliQrSession,
    BilibiliQrState, RawQrPollResult, BILIBILI_PASSPORT_BASE,
};
pub use verify::{
    parse_bilibili_cookie_string, parse_cookie_pairs, parse_x_cookie_string,
    verify_bilibili_credentials, verify_x_credentials, AccountStatus,
};
pub use webview::{
    capture_login_webview_cookies, open_login_webview, AUTH_LOGIN_CAPTURED_EVENT,
};
