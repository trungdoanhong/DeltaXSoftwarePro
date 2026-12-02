//! TCP links against a loopback server that plays the device.

mod common;

use common::*;
use deltax_contract::{now_ms, ErrorCode, LinkConfig, LinkEvent, LinkOpener, OpenLink};
use deltax_link::SystemLinks;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

/// Opens a link to a fresh loopback listener; returns the link and the device's socket.
async fn connect() -> (OpenLink, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let config = LinkConfig::Tcp {
        host: "127.0.0.1".into(),
        port,
    };
    let links = SystemLinks::new();
    let (link, accepted) = tokio::join!(links.open(&config), listener.accept());
    let link = link.expect("connect to the loopback device");
    let (device, _) = accepted.unwrap();
    device.set_nodelay(true).unwrap();
    assert_eq!(link.description, format!("127.0.0.1:{port}"));
    (link, device)
}

/// Reads from the device socket until it reports end of stream (or an error).
async fn device_sees_the_end(device: &mut TcpStream) {
    let mut sink = [0u8; 1024];
    let ended = async {
        loop {
            match device.read(&mut sink).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
    };
    tokio::time::timeout(WAIT, ended)
        .await
        .expect("the socket was not released");
}

#[tokio::test]
async fn round_trip() {
    let (mut link, device) = connect().await;
    let mut device = BufReader::new(device);

    link.tx.send_line("IsDelta").await.unwrap();
    let mut received = String::new();
    device.read_line(&mut received).await.unwrap();
    assert_eq!(received, "IsDelta\n");

    let before = now_ms();
    device.get_mut().write_all(b"YesDelta\r\n").await.unwrap();
    match next_event(&mut link).await {
        Some(LinkEvent::Line { text, at }) => {
            assert_eq!(text, "YesDelta");
            assert!(at >= before && at <= now_ms(), "timestamp {at}");
        }
        other => panic!("expected a line, got {other:?}"),
    }

    // A protocol that needs CRLF ends its line with `\r`; the link only adds `\n`.
    link.tx.send_line("M360 E0\r").await.unwrap();
    received.clear();
    device.read_line(&mut received).await.unwrap();
    assert_eq!(received, "M360 E0\r\n");
}

#[tokio::test]
async fn crlf_empty_lines_and_split_packets() {
    let (mut link, mut device) = connect().await;

    device.write_all(b"Ok\r\n\r\n\n\nX:1").await.unwrap();
    expect_lines(&mut link, &["Ok"]).await;
    // The rest of the line arrives in later packets, the `\r` apart from its `\n`.
    tokio::time::sleep(Duration::from_millis(30)).await;
    device.write_all(b"0.5 Y:2\r").await.unwrap();
    tokio::time::sleep(Duration::from_millis(30)).await;
    device.write_all(b"\nDone\n").await.unwrap();
    expect_lines(&mut link, &["X:10.5 Y:2", "Done"]).await;

    // Invalid UTF-8 is replaced, not dropped; a lone `\r` inside a line is kept.
    device.write_all(b"\xffOk\ra\r\n").await.unwrap();
    expect_lines(&mut link, &["\u{fffd}Ok\ra"]).await;
}

#[tokio::test]
async fn long_lines_are_cut_at_4096_bytes() {
    let (mut link, mut device) = connect().await;

    let mut data = vec![b'a'; 5000];
    data.extend_from_slice(b"\r\nOk\n");
    device.write_all(&data).await.unwrap();
    assert_eq!(expect_line(&mut link).await, "a".repeat(4096));
    assert_eq!(expect_line(&mut link).await, "a".repeat(5000 - 4096));
    assert_eq!(expect_line(&mut link).await, "Ok");

    // Exactly 4096 bytes is still one line.
    let mut data = vec![b'b'; 4096];
    data.extend_from_slice(b"\r\nOk\n");
    device.write_all(&data).await.unwrap();
    assert_eq!(expect_line(&mut link).await, "b".repeat(4096));
    assert_eq!(expect_line(&mut link).await, "Ok");
}

#[tokio::test]
async fn lines_keep_their_order_in_both_directions() {
    let (mut link, device) = connect().await;
    let (device_rx, mut device_tx) = device.into_split();

    let to_host: String = (0..500).map(|i| format!("pos {i}\r\n")).collect();
    let device_side = tokio::spawn(async move {
        device_tx.write_all(to_host.as_bytes()).await.unwrap();
        let mut received = Vec::new();
        let mut lines = BufReader::new(device_rx).lines();
        while received.len() < 500 {
            received.push(lines.next_line().await.unwrap().expect("host closed early"));
        }
        (received, device_tx)
    });

    for i in 0..500 {
        link.tx.send_line(&format!("G1 X{i}")).await.unwrap();
    }
    for i in 0..500 {
        assert_eq!(expect_line(&mut link).await, format!("pos {i}"));
    }
    let (received, _device_tx) = tokio::time::timeout(WAIT, device_side)
        .await
        .expect("the device did not get every line")
        .unwrap();
    let expected: Vec<String> = (0..500).map(|i| format!("G1 X{i}")).collect();
    assert_eq!(received, expected);
}

#[tokio::test]
async fn remote_close_reports_disconnected_as_the_last_event() {
    let (mut link, mut device) = connect().await;

    // Lines sent before the device went away still arrive, in order, before `Closed`.
    device.write_all(b"Ok\nBye\r\nhalf a li").await.unwrap();
    device.shutdown().await.unwrap();
    drop(device);

    expect_lines(&mut link, &["Ok", "Bye"]).await;
    let reason = expect_disconnected(&mut link).await;
    assert!(reason.message.contains("127.0.0.1"), "{}", reason.message);

    // From now on sending fails, with the reason of the drop.
    let err = link.tx.send_line("G28").await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Disconnected);
    assert_eq!(err.message, reason.message);
    // Closing a link that already dropped changes nothing.
    close_quickly(&link).await;
    assert_eq!(next_event(&mut link).await, None);
}

#[tokio::test]
async fn local_close_reports_closed_exactly_once() {
    let (mut link, mut device) = connect().await;
    device.write_all(b"Ok\n").await.unwrap();
    expect_lines(&mut link, &["Ok"]).await;

    close_quickly(&link).await;
    // The socket is already released when `close` returns.
    device_sees_the_end(&mut device).await;
    expect_send_refused(&link).await;

    close_quickly(&link).await;
    close_quickly(&link).await;
    assert_eq!(expect_closed(&mut link).await, None);
    expect_send_refused(&link).await;
}

#[tokio::test]
async fn close_returns_while_the_owner_is_not_reading() {
    let (mut link, device) = connect().await;
    let (_device_rx, mut device_tx) = device.into_split();

    // Far more lines than the link queues; nobody takes them, so the device ends up blocked.
    let flood = tokio::spawn(async move {
        let chunk: String = (0..1000).map(|i| format!("line {i:04}\n")).collect();
        for _ in 0..2000 {
            if device_tx.write_all(chunk.as_bytes()).await.is_err() {
                break;
            }
        }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;

    close_quickly(&link).await;
    // The socket was released: the device's writes fail and the flood ends.
    tokio::time::timeout(WAIT, flood)
        .await
        .expect("the socket was not released")
        .unwrap();

    // What was queued is still delivered in order, then `Closed`, then nothing.
    let mut count = 0usize;
    loop {
        match next_event(&mut link).await {
            Some(LinkEvent::Line { text, .. }) => {
                assert_eq!(text, format!("line {:04}", count % 1000));
                count += 1;
            }
            Some(LinkEvent::Closed { reason }) => {
                assert_eq!(reason, None);
                break;
            }
            None => panic!("the channel ended without Closed"),
        }
    }
    assert!(count > 0);
    assert_eq!(next_event(&mut link).await, None);
}

/// A caller that stops waiting for `send_line` must not leave half a line on the wire: the
/// next line would be glued to it and the device would run a command nobody sent.
#[tokio::test]
async fn a_cancelled_send_never_splits_a_line() {
    let (link, device) = connect().await;
    let line = |i: usize| {
        char::from(b'a' + (i % 26) as u8)
            .to_string()
            .repeat(64 * 1024)
    };

    // The device does not read yet: after a few lines the buffers are full and a send hangs.
    let mut sent = 0;
    loop {
        let text = line(sent);
        sent += 1;
        match tokio::time::timeout(Duration::from_millis(200), link.tx.send_line(&text)).await {
            Ok(result) => result.unwrap(),
            Err(_) => break, // gave up in the middle of this line
        }
        assert!(sent < 4096, "the loopback buffers never filled up");
    }

    // The device starts reading: every line arrives whole, the abandoned one included.
    let tx = link.tx.clone();
    let last = tokio::spawn(async move { tx.send_line("end").await });
    let mut lines = BufReader::new(device).lines();
    for i in 0..sent {
        let got = tokio::time::timeout(WAIT, lines.next_line())
            .await
            .expect("the device did not get every line")
            .unwrap()
            .expect("the link closed early");
        assert!(got == line(i), "line {i} of {sent} arrived damaged");
    }
    assert_eq!(lines.next_line().await.unwrap().as_deref(), Some("end"));
    last.await.unwrap().unwrap();
}

/// A device that stops reading: once the network buffers are full a send cannot complete,
/// and after 5 s the link is given up. (This test takes those 5 s.)
#[tokio::test]
async fn a_device_that_stops_reading_drops_the_link() {
    let (mut link, _device) = connect().await;

    let line = "x".repeat(64 * 1024);
    let started = Instant::now();
    let mut failure = None;
    for _ in 0..4096 {
        if let Err(e) = link.tx.send_line(&line).await {
            failure = Some(e);
            break;
        }
    }
    let failure = failure.expect("256 MiB cannot fit in the loopback buffers");
    assert_eq!(failure.code, ErrorCode::Disconnected, "{failure:?}");
    assert!(started.elapsed() < Duration::from_secs(20));

    let reason = expect_disconnected(&mut link).await;
    assert_eq!(reason, failure);
    expect_send_refused(&link).await;
}

#[tokio::test]
async fn dropping_the_link_releases_the_socket() {
    let (link, mut device) = connect().await;
    drop(link);
    device_sees_the_end(&mut device).await;

    // Dropping only the sink closes the link too: the owner is told.
    let (link, mut device) = connect().await;
    let OpenLink { tx, mut rx, .. } = link;
    drop(tx);
    device_sees_the_end(&mut device).await;
    let event = tokio::time::timeout(WAIT, rx.recv()).await.unwrap();
    assert_eq!(event, Some(LinkEvent::Closed { reason: None }));
}

#[tokio::test]
async fn connecting_to_a_closed_port_fails() {
    // A port that was just free: bind it, note the number, release it.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let started = Instant::now();
    let err = SystemLinks::new()
        .open(&LinkConfig::Tcp {
            host: "127.0.0.1".into(),
            port,
        })
        .await
        .err()
        .expect("nothing listens there");
    // Refused at once on Unix; Windows may only time out.
    assert!(
        matches!(err.code, ErrorCode::NotFound | ErrorCode::Timeout),
        "{err:?}"
    );
    assert!(
        err.message.contains(&format!("127.0.0.1:{port}")),
        "{}",
        err.message
    );
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn simulated_links_are_refused() {
    let err = SystemLinks::new()
        .open(&LinkConfig::Simulated {
            model: "delta-x-3".into(),
        })
        .await
        .err()
        .expect("simulated links belong to the engine");
    assert_eq!(err.code, ErrorCode::Unsupported);
}
