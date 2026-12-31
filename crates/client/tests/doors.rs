//! The doors of the server: nothing opens without the right key.
mod net;
use bos_client::Client;
use bos_server::Options;
use net::server::PASSWORD;
use net::server::common::*;
use net::*;
use serde_json::{Value, json};

#[test]
fn every_address_needs_a_sign_in() {
    let net = Net::start();
    let mut x = shop("unregistered");
    x.product("Soap", 100, 50, 5, "EXEMPT");
    let _owner = net.first(x, "asha");
    let c = net.client();
    let get = [
        "/v1/hello",
        "/v1/changes?after=0",
        "/v1/held",
        "/v1/pictures",
        "/v1/pictures/00",
        "/v1/space",
        "/v1/backups",
        "/v1/backups/1",
    ];
    let post = [
        "/v1/changes",
        "/v1/first/part",
        "/v1/first/done",
        "/v1/invites",
        "/v1/held/1",
        "/v1/password",
        "/v1/sign-out",
        "/v1/backups",
    ];
    for token in ["", "0123456789abcdef", "' OR 1=1 --"] {
        for path in get {
            assert_eq!(
                c.get::<Value>(path, token).unwrap_err().code(),
                "not_signed_in",
                "{path}"
            );
        }
        for path in post {
            let e = c.post::<Value>(path, token, &json!({})).unwrap_err();
            assert_eq!(e.code(), "not_signed_in", "{path}");
        }
    }
    assert_eq!(
        c.get::<Value>("/v1/unknown", "").unwrap_err().code(),
        "not_found"
    );
}

#[test]
fn passwords_and_tokens() {
    let net = Net::start();
    let owner = net.first(shop("unregistered"), "asha");
    let c = net.client();
    let sign_in = |login: &str, password: &str| {
        c.post::<Value>(
            "/v1/sign-in",
            "",
            &json!({ "login": login, "password": password }),
        )
    };
    // A wrong name and a wrong password look the same.
    assert_eq!(
        sign_in("nobody", PASSWORD).unwrap_err().code(),
        "wrong_password"
    );
    let s = sign_in("asha", PASSWORD).unwrap();
    let refresh = json!({ "refresh_token": s["refresh_token"] });
    let next = c.post::<Value>("/v1/refresh", "", &refresh).unwrap();
    let access = next["access_token"].as_str().unwrap().to_string();
    c.get::<Value>("/v1/hello", &access).unwrap();
    // The old token again, much later: somebody has a copy, so all of them end.
    net.server
        .now
        .fetch_add(3_600_000, std::sync::atomic::Ordering::SeqCst);
    assert!(c.post::<Value>("/v1/refresh", "", &refresh).is_err());
    assert_eq!(
        c.get::<Value>("/v1/hello", &access).unwrap_err().code(),
        "not_signed_in"
    );
    let refresh = json!({ "refresh_token": next["refresh_token"] });
    assert!(c.post::<Value>("/v1/refresh", "", &refresh).is_err());
    // The other phone is not hurt by that.
    owner.sync();
    // After five wrong passwords even the right one has to wait.
    for _ in 0..5 {
        assert_eq!(
            sign_in("asha", "wrong password").unwrap_err().code(),
            "wrong_password"
        );
    }
    assert_eq!(
        sign_in("asha", PASSWORD).unwrap_err().code(),
        "too_many_tries"
    );
    net.server
        .now
        .fetch_add(20 * 60_000, std::sync::atomic::Ordering::SeqCst);
    sign_in("asha", PASSWORD).unwrap();
    // Nothing readable is kept.
    let kept = net.rt.block_on(async {
        let raw = net.server.raw().await;
        let sql = "SELECT (SELECT json_agg(l)::text FROM srv.logins l)||(SELECT json_agg(s)::text FROM srv.sessions s)";
        raw.query_one(sql, &[]).await.unwrap().get::<_, String>(0)
    });
    assert!(kept.contains("$argon2id$"));
    let connection = owner.s().connection().unwrap();
    for secret in [
        PASSWORD,
        &access,
        &connection.access_token,
        &connection.refresh_token,
    ] {
        assert!(!kept.contains(secret));
    }
}

#[test]
fn one_address_cannot_try_without_end() {
    let net = Net::with(
        Options {
            tries_per_minute: 5,
            ..Options::default()
        },
        None,
    );
    let c = net.client();
    let body = json!({ "login": "x", "password": "wrong password" });
    let codes: Vec<String> = (0..8)
        .map(|_| {
            c.post::<Value>("/v1/sign-in", "", &body)
                .unwrap_err()
                .code()
        })
        .collect();
    assert_eq!(codes[0], "wrong_password");
    assert_eq!(codes[7], "too_many_tries");
}

#[test]
fn a_false_server_is_noticed() {
    let (net, other) = (Net::start(), Net::start());
    let address = format!("https://{}", net.address);
    let e = Client::new(&address, &other.fingerprint).err().unwrap();
    assert_eq!(e.code(), "other_server");
    // Without the fingerprint the certificate has to come from a known authority.
    let c = Client::new(&address, "").unwrap();
    assert!(c.get::<Value>("/v1/hello", "secret").is_err());
    for bad in [
        "http://shop.example",
        "ftp://x",
        "https://a@b",
        "",
        "https://x/y",
    ] {
        assert_eq!(
            Client::new(bad, "").err().unwrap().code(),
            "bad_address",
            "{bad}"
        );
    }
    let e = Client::new("https://127.0.0.1:1", &net.fingerprint)
        .err()
        .unwrap();
    assert_eq!(e.code(), "offline");
}

#[test]
fn too_big_and_broken_messages_are_refused() {
    let net = Net::start();
    let owner = net.first(shop("unregistered"), "asha");
    let c = net.client();
    let token = owner.s().connection().unwrap().access_token;
    let big = json!({ "login": "x".repeat(40_000), "password": "y" });
    assert!(c.post::<Value>("/v1/sign-in", "", &big).is_err());
    // A small packed message that grows to a very big one.
    let bomb = json!({ "events": [{ "id": " ".repeat(60 << 20) }] });
    assert!(c.post::<Value>("/v1/changes", &token, &bomb).is_err());
    assert!(
        c.post::<Value>("/v1/changes", &token, &json!({ "events": 5 }))
            .is_err()
    );
    owner.sync();
}
