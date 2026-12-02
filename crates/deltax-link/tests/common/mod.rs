//! Helpers shared by the link tests.
#![allow(dead_code)] // each test file uses its own subset

use deltax_contract::{Error, ErrorCode, LinkEvent, OpenLink};
use std::time::Duration;

/// Upper bound for anything a test waits for.
pub const WAIT: Duration = Duration::from_secs(10);

/// The next event of the link, or `None` when its channel ended.
pub async fn next_event(link: &mut OpenLink) -> Option<LinkEvent> {
    tokio::time::timeout(WAIT, link.rx.recv())
        .await
        .expect("timed out waiting for a link event")
}

pub async fn expect_line(link: &mut OpenLink) -> String {
    match next_event(link).await {
        Some(LinkEvent::Line { text, .. }) => text,
        other => panic!("expected a line, got {other:?}"),
    }
}

pub async fn expect_lines(link: &mut OpenLink, expected: &[&str]) {
    for want in expected {
        assert_eq!(expect_line(link).await, *want);
    }
}

/// Expects `Closed` as the very last event and returns its reason.
pub async fn expect_closed(link: &mut OpenLink) -> Option<Error> {
    let reason = match next_event(link).await {
        Some(LinkEvent::Closed { reason }) => reason,
        other => panic!("expected Closed, got {other:?}"),
    };
    assert_eq!(
        next_event(link).await,
        None,
        "Closed must be the last event"
    );
    reason
}

pub async fn expect_disconnected(link: &mut OpenLink) -> Error {
    let reason = expect_closed(link)
        .await
        .expect("a dropped link must give a reason");
    assert_eq!(reason.code, ErrorCode::Disconnected, "{}", reason.message);
    reason
}

/// Sending on a link that is closed or lost fails with `disconnected`.
pub async fn expect_send_refused(link: &OpenLink) {
    let err = tokio::time::timeout(WAIT, link.tx.send_line("G28"))
        .await
        .expect("send_line on a closed link must return")
        .expect_err("send_line on a closed link must fail");
    assert_eq!(err.code, ErrorCode::Disconnected, "{}", err.message);
}

/// `close()` must return quickly, however often it is called.
pub async fn close_quickly(link: &OpenLink) {
    tokio::time::timeout(Duration::from_secs(1), link.tx.close())
        .await
        .expect("close() took too long");
}
