//! Checks that need environment variables. The parent test starts a child
//! process of this test binary with the variables set at launch, so that no
//! process changes its environment while it runs.
mod common;

use common::{Mock, Reply};
use olostep::*;
use std::process::Command;

const CHILD: &str = "OLOSTEP_TEST_CHILD";
const TARGET: &str = "OLOSTEP_TEST_TARGET";
const PROXY_VARIABLES: [&str; 6] = [
    "HTTP_PROXY",
    "http_proxy",
    "ALL_PROXY",
    "all_proxy",
    "HTTPS_PROXY",
    "https_proxy",
];

fn run_child(mode: &str, target: &str, configure: impl FnOnce(&mut Command)) {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "environment_key_and_proxies",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, mode)
        .env(TARGET, target)
        .env_remove(API_KEY_ENV)
        .env_remove("NO_PROXY")
        .env_remove("no_proxy");
    for name in PROXY_VARIABLES {
        command.env_remove(name);
    }
    configure(&mut command);
    let status = command.status().unwrap();
    assert!(status.success(), "the child {mode} failed");
}

/// Runs in the child process.
fn child(mode: &str) {
    let target = std::env::var(TARGET).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        match mode {
            "key" => {
                Client::from_env().unwrap();
                let from_env =
                    Client::with_config(Config::default().base_url(target.clone())).unwrap();
                from_env.get_map("from-env").await.unwrap();
                let explicit =
                    Client::with_config(Config::default().api_key("explicit-key").base_url(target))
                        .unwrap();
                explicit.get_map("explicit").await.unwrap();
            }
            "missing" => assert!(matches!(Client::from_env(), Err(Error::Validation(_)))),
            "proxy" => {
                let client =
                    Client::with_config(Config::default().api_key(common::KEY).base_url(target))
                        .unwrap();
                client.get_map("through-proxy").await.unwrap();
            }
            "https-proxy" => {
                // The proxy refuses the tunnel, so the request fails.
                let client =
                    Client::with_config(Config::default().api_key(common::KEY).base_url(target))
                        .unwrap();
                assert!(client.get_map("through-proxy").await.is_err());
            }
            "https-no-proxy" => {
                let config = Config::default()
                    .api_key(common::KEY)
                    .base_url(target)
                    .no_proxy();
                let error = Client::with_config(config)
                    .unwrap()
                    .get_map("direct")
                    .await
                    .unwrap_err();
                let Error::Transport(transport) = &error else {
                    panic!("{error}")
                };
                assert!(transport.is_connect(), "{error}");
            }
            other => panic!("unknown child mode {other}"),
        }
    });
}

#[test]
fn environment_key_and_proxies() {
    if let Ok(mode) = std::env::var(CHILD) {
        return child(&mode);
    }
    let target = Mock::new(|_, _| Reply::json(common::map()));

    // The key comes from OLOSTEP_API_KEY when the config has none, and an
    // explicit key wins.
    run_child("key", &target.url, |c| {
        c.env(API_KEY_ENV, "environment-key");
    });
    let auth: Vec<_> = target
        .requests()
        .iter()
        .map(|r| r.headers["authorization"].clone())
        .collect();
    assert_eq!(auth, ["Bearer environment-key", "Bearer explicit-key"]);
    run_child("missing", &target.url, |_| {});

    // A loopback base URL never goes through a proxy from the environment,
    // because the proxy would see the API key in plain text.
    let proxy = Mock::new(|_, _| Reply::json(common::map()));
    run_child("proxy", &target.url, |c| {
        for name in PROXY_VARIABLES {
            c.env(name, &proxy.url);
        }
    });
    assert_eq!(proxy.count(), 0, "the request went through the proxy");
    assert_eq!(target.count(), 3);

    // HTTPS requests use the proxy from the environment by default: the
    // proxy gets a CONNECT request for the API host. With Config::no_proxy,
    // the client connects directly. Here the API is a closed loopback port.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = closed.local_addr().unwrap();
    drop(closed);
    let https = format!("https://{address}");
    let tunnel = Mock::new(|_, _| Reply::bytes(502, "no tunnel"));
    let configure = |c: &mut Command| {
        for name in PROXY_VARIABLES {
            c.env(name, &tunnel.url);
        }
    };
    run_child("https-proxy", &https, configure);
    let requests = tunnel.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        (requests[0].method.as_str(), requests[0].target.as_str()),
        ("CONNECT", address.to_string().as_str())
    );
    run_child("https-no-proxy", &https, configure);
    assert_eq!(tunnel.count(), 1, "Config::no_proxy still used the proxy");
}
