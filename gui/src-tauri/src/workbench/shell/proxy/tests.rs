use super::*;

#[test]
fn absolute_form_targets_become_origin_form_without_panicking() {
    for (absolute, origin) in [
        ("http://example.com?x=1", "/?x=1"),
        ("http://example.com", "/"),
        ("http://example.com/a/b?c", "/a/b?c"),
        ("http://example.com:8080/", "/"),
    ] {
        let uri: hyper::Uri = absolute.parse().unwrap();
        assert_eq!(origin_form(&uri).unwrap().to_string(), origin, "{absolute}");
    }
}

#[test]
fn admission_requires_domain_boundaries_and_rejects_ip_literals() {
    let sites = vec!["example.com".into(), "*.example.org".into()];
    for host in [
        "example.com",
        "EXAMPLE.COM",
        "a.example.org",
        "a.b.example.org",
    ] {
        assert!(allowed(host, &sites), "{host}");
    }
    for host in [
        "example.org",
        "badexample.com",
        "example.com.evil.org",
        "127.0.0.1",
        "[::1]",
        "2130706433",
        "example.com.",
        "a..example.org",
    ] {
        assert!(!allowed(host, &sites), "{host}");
    }
}

#[test]
fn any_private_dns_answer_rejects_the_entire_destination() {
    let public = "93.184.215.14:443".parse().unwrap();
    assert!(public_addresses(&[public]));
    assert!(!public_addresses(&[]));
    for address in [
        "127.0.0.1:443",
        "10.0.0.1:443",
        "169.254.169.254:80",
        "[::ffff:127.0.0.1]:443",
        "[::1]:80",
    ] {
        assert!(!public_addresses(&[public, address.parse().unwrap()]));
    }
}

#[tokio::test]
async fn blocked_http_connect_and_socks_never_reach_a_local_service() {
    let target = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let proxy = Proxy::start(vec!["localhost.test".into()]).await.unwrap();
    for request in [
        format!("GET http://127.0.0.1:{}/ HTTP/1.1\r\nHost: localhost.test\r\nConnection: close\r\n\r\n", target.local_addr().unwrap().port()),
        "CONNECT forbidden.example:443 HTTP/1.1\r\nHost: localhost.test\r\nConnection: close\r\n\r\n".into(),
        "GET http://forbidden.example/ HTTP/1.1\r\nHost: localhost.test\r\nConnection: close\r\n\r\n".into(),
    ] {
        let mut client = TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, proxy.port)).await.unwrap();
        client.write_all(request.as_bytes()).await.unwrap();
        let mut result = String::new();
        client.read_to_string(&mut result).await.unwrap();
        assert!(result.starts_with("HTTP/1.1 403"), "{result}");
    }
    let mut client = TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, proxy.port))
        .await
        .unwrap();
    client.write_all(&[5, 1, 0]).await.unwrap();
    let mut reply = [0; 2];
    client.read_exact(&mut reply).await.unwrap();
    assert_eq!(reply, [5, 0]);
    client
        .write_all(&[5, 1, 0, 1, 127, 0, 0, 1, 0, 80])
        .await
        .unwrap();
    match client.read(&mut reply).await {
        Ok(0) => {}
        Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => {}
        other => panic!("Forbidden SOCKS request remained open: {other:?}"),
    }
    assert!(
        tokio::time::timeout(Duration::from_millis(100), target.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn dropping_proxy_closes_open_clients_and_listener() {
    let proxy = Proxy::start(vec![]).await.unwrap();
    let port = proxy.port;
    let mut client = TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    client.write_all(&[5, 1, 0]).await.unwrap();
    let mut reply = [0; 2];
    client.read_exact(&mut reply).await.unwrap();
    drop(proxy);
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(2), client.read(&mut reply))
            .await
            .unwrap()
            .unwrap(),
        0
    );
    assert!(TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
        .await
        .is_err());
}

#[tokio::test]
async fn the_listener_outlasts_failed_accepts_until_a_long_run_or_cancellation() {
    let quick = AcceptRetry {
        pause: Duration::from_millis(1),
        limit: 5,
    };
    let cancel = CancellationToken::new();
    let failures = |count: u32| {
        let mut calls = 0;
        move || {
            calls += 1;
            let result = if calls <= count {
                Err(std::io::Error::other("Too many open files"))
            } else {
                Ok(calls)
            };
            std::future::ready(result)
        }
    };
    // A burst of descriptor exhaustion or aborted handshakes is ridden out.
    assert_eq!(next_client(&mut failures(4), &cancel, quick).await, Some(5));
    // An unbroken run of failures ends the listener.
    assert_eq!(next_client(&mut failures(10), &cancel, quick).await, None);
    // Stopping the command ends it even between retries.
    cancel.cancel();
    assert_eq!(next_client(&mut failures(0), &cancel, quick).await, None);
}
