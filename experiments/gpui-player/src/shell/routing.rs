use super::Action::*;
use super::*;
use neri_platform::api::{
    network::{self, DNS_PROVIDERS, NetworkRoute, ProxyEndpoint, parse_doh_endpoint},
    transport::{self, FallbackHttp},
};
use std::sync::RwLock;

// Keep the preference and the platform resolver generation together when
// another thread is creating a primary/fallback pair.
static DIRECT: RwLock<bool> = RwLock::new(false);
pub(super) fn direct() -> bool {
    *DIRECT.read().unwrap()
}
pub(super) fn stream(source: &neri_model::TrackSource) -> reqwest::ClientBuilder {
    use neri_model::TrackSource::*;
    let target = match source {
        Netease => "netease",
        Bilibili => "bilibili",
        Youtube => "youtube",
        Subsonic => "subsonic",
        _ => return http(),
    };
    let direct = DIRECT.read().unwrap();
    network::configure(
        reqwest::Client::builder(),
        *direct ^ transport::prefers_fallback_route(target),
    )
}
pub(crate) fn http() -> reqwest::ClientBuilder {
    let direct = DIRECT.read().unwrap();
    network::configure(reqwest::Client::builder(), *direct)
}
pub(super) fn transport(
    target: &'static str,
    seconds: u64,
    setup: impl Fn(reqwest::ClientBuilder) -> reqwest::ClientBuilder,
) -> Result<FallbackHttp, String> {
    let direct = DIRECT.read().unwrap();
    let build = |mode| {
        network::configure(
            setup(reqwest::Client::builder().timeout(Duration::from_secs(seconds))),
            mode,
        )
        .build()
        .map_err(|_| "网络初始化失败".to_string())
    };
    Ok(FallbackHttp::with_fallback(
        &build(*direct)?,
        &build(!*direct)?,
        target,
    ))
}
impl diagnostics::Options {
    fn endpoint(&mut self, proxy: bool, value: &str) -> bool {
        if proxy {
            self.proxy = if value.is_empty() {
                String::new()
            } else if let Some(p) = ProxyEndpoint::parse(value) {
                p.uri()
            } else {
                return false;
            }
        } else {
            self.doh = if value.is_empty() {
                String::new()
            } else if let Some(u) = parse_doh_endpoint(value) {
                u.to_string()
            } else {
                return false;
            }
        }
        true
    }
    pub(super) fn install_route(&self) {
        let route = NetworkRoute {
            bypass_proxy: self.direct,
            proxy: ProxyEndpoint::parse(&self.proxy),
            doh: parse_doh_endpoint(&self.doh),
        };
        let mut direct = DIRECT.write().unwrap();
        network::install(&route);
        transport::forget_routes();
        *direct = route.prefers_direct();
    }
}
impl Shell {
    pub(super) fn change_endpoint(&mut self, proxy: bool, value: &str) -> bool {
        if !self.state.system.endpoint(proxy, value) {
            return false;
        }
        self.route_changed();
        true
    }
    pub(super) fn route_changed(&mut self) {
        self.state.system.install_route();
        self.diagnostics.reset_network();
        self.status = if self.cloud.reroute().is_ok() {
            "网络设置已更新"
        } else {
            "网易云会话更新失败，请重新登录"
        }
        .into();
        self.save();
    }
    pub(super) fn route_view(&self, cx: &mut Context<Player>) -> Div {
        let p = &self.state.system;
        let set = |proxy, value| System(diagnostics::Op::Endpoint(proxy, value));
        let proxy = !p.proxy.is_empty();
        let dns = if p.doh.is_empty() {
            "系统 DNS".to_owned()
        } else {
            parse_doh_endpoint(&p.doh)
                .and_then(|u| u.host_str().map(str::to_owned))
                .unwrap_or("地址无效".into())
        };
        column()
            .gap_3()
            .child(
                self.system_card(
                    54,
                    "自定义代理",
                    if proxy {
                        p.proxy.clone()
                    } else {
                        "未启用 · HTTP / SOCKS5".into()
                    },
                    row()
                        .child(button("配置", false, Edit(input::Kind::Route(true)), cx))
                        .when(proxy, |r| r.child(button("关闭", false, set(true, ""), cx))),
                ),
            )
            .when(proxy, |d| {
                d.child(
                    div()
                        .text_sm()
                        .opacity(0.72)
                        .child("自定义代理优先于系统设置，目标域名由代理解析。"),
                )
            })
            .child(self.system_card(
                54,
                "DNS over HTTPS",
                dns,
                row().child(button("自定义", false, Edit(input::Kind::Route(false)), cx)),
            ))
            .child(
                row()
                    .flex_wrap()
                    .gap_2()
                    .child(button("系统", p.doh.is_empty(), set(false, ""), cx))
                    .children(
                        DNS_PROVIDERS
                            .iter()
                            .map(|v| button(v.title, p.doh == v.url, set(false, v.url), cx)),
                    ),
            )
    }
}
impl Player {
    pub(super) fn verify_route(&mut self, cx: &mut Context<Self>) {
        self.act(Preferences(settings::Tab::Network), cx);
        self.act(System(diagnostics::Op::Direct), cx);
        self.act(
            System(diagnostics::Op::Endpoint(false, DNS_PROVIDERS[0].url)),
            cx,
        );
        for (proxy, value) in [
            (false, "https://dns.example.org/dns-query"),
            (true, "SOCKS5://127.0.0.1:1080"),
        ] {
            self.act(Edit(input::Kind::Route(proxy)), cx);
            self.shell.as_mut().unwrap().field.value = value.into();
            self.act(Submit, cx);
        }
        self.act(System(diagnostics::Op::Direct), cx);
        let s = self.shell.as_ref().unwrap();
        assert!(s.state.system.direct && !direct());
        assert_eq!(s.state.system.proxy, "socks5://127.0.0.1:1080");
        assert_eq!(s.state.system.doh, "https://dns.example.org/dns-query");
        println!("PASS network editor preset, custom DoH, SOCKS5 priority and normalization");
    }
}

pub(crate) fn check(args: Vec<String>) {
    let path = state_file().unwrap();
    assert!(path.starts_with(std::env::current_dir().unwrap().join("fixture")));
    let port = |i: usize| args[i].parse::<u16>().unwrap();
    let url = format!("http://native-route.test:{}/probe", port(1));
    let doh = format!("https://127.0.0.1:{}/dns-query", port(2));
    let proxy = format!("http://127.0.0.1:{}", port(3));
    let mut state: State = if args[0] == "save" {
        State::default()
    } else {
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap()
    };
    let p = &mut state.system;
    if args[0] == "save" {
        p.direct = true;
        assert!(p.endpoint(true, &proxy) && p.endpoint(false, &doh));
        assert!(
            !p.endpoint(true, "http://user@127.0.0.1:80") && !p.endpoint(false, "http://invalid")
        );
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, serde_json::to_vec(&state).unwrap()).unwrap();
        println!("PASS saved proxy and DNS; rejected invalid replacements");
        return;
    }
    assert!(p.direct && p.proxy == proxy && p.doh == doh);
    p.install_route();
    let runtime = cloud::runtime().unwrap();
    let get = || {
        runtime.block_on(async {
            transport("route-test", 5, |b| b)
                .unwrap()
                .send(|c| c.get(&url))
                .await?
                .text()
                .await
        })
    };
    assert_eq!(get().unwrap(), "proxy");
    assert!(p.endpoint(true, &format!("socks5://127.0.0.1:{}", port(4))));
    p.install_route();
    assert_eq!(get().unwrap(), "socks");
    assert!(p.endpoint(true, &format!("http://127.0.0.1:{}", port(5))));
    p.install_route();
    assert_eq!(get().unwrap(), "direct");
    assert!(transport::prefers_fallback_route("route-test"));
    assert!(p.endpoint(true, ""));
    p.install_route();
    assert!(!transport::prefers_fallback_route("route-test") && direct());
    for _ in 0..2 {
        assert_eq!(get().unwrap(), "direct")
    }
    assert!(p.endpoint(false, &format!("https://127.0.0.1:{}/fail", port(2))));
    p.install_route();
    assert!(get().is_err());
    assert!(p.endpoint(false, &doh));
    p.install_route();
    assert_eq!(get().unwrap(), "direct");
    println!(
        "PASS restart HTTP proxy, SOCKS5 remote DNS, transport fallback, DoH cache reset, failure and recovery"
    );
}
