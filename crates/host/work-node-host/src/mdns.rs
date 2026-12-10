//! Advertise the collaboration listener on its permitted LAN address.
use super::Sharing;
use mdns_sd::{IfKind, ServiceDaemon, ServiceInfo};
use rpi_node::MDNS_SERVICE_TYPE;
use rpi_node_core::{DISCOVERY_PATH, NodeIdentity, PROTOCOL, VERSION};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use work_node_service::{DiscoveryName, HttpServer, ServerConfig};

pub(super) struct MdnsState {
    daemon: Option<ServiceDaemon>,
    fullname: Option<String>,
    identity: NodeIdentity,
    endpoint: Option<SocketAddr>,
    name: DiscoveryName,
}

impl MdnsState {
    pub(super) fn new(
        owner_epoch: String,
        server: &HttpServer,
        config: &ServerConfig,
        routed_ip: Option<Ipv4Addr>,
    ) -> Self {
        Self {
            daemon: None,
            fullname: None,
            identity: NodeIdentity {
                node_id: config.node_id.clone(),
                owner_epoch,
            },
            endpoint: endpoint(
                server.address(),
                routed_ip,
                config.bind.port(),
                &config.allowed_hosts,
            ),
            name: server.discovery_name(),
        }
    }

    pub(super) fn publish_name(&self, info: &Sharing) {
        self.name.set(info.device_name.as_deref().filter(|name| {
            info.enabled && info.discovery_enabled == Some(true) && !name.is_empty()
        }));
    }

    pub(super) fn set_enabled(&mut self, enabled: bool) -> Result<(), String> {
        if !enabled {
            if let (Some(daemon), Some(name)) = (&self.daemon, &self.fullname) {
                daemon
                    .unregister(name)
                    .map_err(|error| format!("无法停止节点发现：{error}"))?;
                self.fullname = None;
            }
        } else if self.fullname.is_none() {
            let endpoint = self
                .endpoint
                .ok_or("HTTP 监听入口没有允许发现的局域网地址")?;
            let service = service_info(&self.identity, endpoint)?;
            if self.daemon.is_none() {
                self.daemon = Some(
                    ServiceDaemon::new().map_err(|error| format!("无法启动节点发现：{error}"))?,
                );
            }
            let fullname = service.get_fullname().to_owned();
            self.daemon
                .as_ref()
                .expect("initialized above")
                .register(service)
                .map_err(|error| format!("无法发布节点发现：{error}"))?;
            self.fullname = Some(fullname);
        }
        Ok(())
    }
}

impl Drop for MdnsState {
    fn drop(&mut self) {
        let _ = self.set_enabled(false);
        if let Some(daemon) = &self.daemon {
            let _ = daemon.shutdown();
        }
    }
}

fn endpoint(
    bound: SocketAddr,
    routed_ip: Option<Ipv4Addr>,
    configured_port: u16,
    allowed_hosts: &[String],
) -> Option<SocketAddr> {
    if bound.port() == 0 || bound.ip().is_loopback() || bound.ip().is_multicast() {
        return None;
    }
    match bound.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => {
            let ip = routed_ip.filter(Ipv4Addr::is_private)?;
            let addr = SocketAddr::from((ip, bound.port()));
            // bind_listener substitutes the assigned port in configured `host:0` entries.
            let configured = SocketAddr::from((ip, configured_port)).to_string();
            let actual = addr.to_string();
            let default_http_host = ip.to_string();
            allowed_hosts
                .iter()
                .any(|host| {
                    host == &actual
                        || host == &configured
                        || (bound.port() == 80 && host == &default_http_host)
                })
                .then_some(addr)
        }
        IpAddr::V4(ip) if ip.is_broadcast() => None,
        // Existing IPv4-only clients ignore AAAA. Scoped link-local addresses cannot
        // be used as an HTTP origin without the receiving device's interface index.
        IpAddr::V6(ip)
            if ip.is_unspecified()
                || ip.is_unicast_link_local()
                || ip.to_ipv4_mapped().is_some() =>
        {
            None
        }
        // The HTTP service permits the exact bound socket authority.
        _ => Some(bound),
    }
}

fn service_info(identity: &NodeIdentity, endpoint: SocketAddr) -> Result<ServiceInfo, String> {
    identity.validate().map_err(|error| error.to_string())?;
    // Match rpi-node's deterministic DNS instance and host labels.
    let suffix: String = identity
        .node_id
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(10)
        .collect();
    let suffix = if suffix.is_empty() { "node" } else { &suffix };
    let instance = format!("rpi-{suffix}");
    let version = VERSION.to_string();
    let properties = [
        ("protocol", PROTOCOL),
        ("version", &version),
        ("node_id", identity.node_id.as_str()),
        ("owner_epoch", identity.owner_epoch.as_str()),
        ("path", DISCOVERY_PATH),
    ];
    let mut service = ServiceInfo::new(
        MDNS_SERVICE_TYPE,
        &instance,
        &format!("{instance}.local."),
        endpoint.ip(),
        endpoint.port(),
        &properties[..],
    )
    .map_err(|error| format!("无效的节点发现信息：{error}"))?;
    service.set_interfaces(vec![IfKind::Addr(endpoint.ip())]);
    Ok(service)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multihomed_listener_publishes_a_single_compatible_locator() {
        let identity = NodeIdentity {
            node_id: "alpha-123456789".into(),
            owner_epoch: "epoch-42".into(),
        };
        let route = Ipv4Addr::new(10, 0, 0, 2);
        let bound = "192.168.8.7:41023".parse().unwrap();
        let selected = endpoint(bound, Some(route), 0, &[]).unwrap();
        let record = service_info(&identity, selected).unwrap();
        assert!(!record.is_addr_auto());
        assert_eq!(record.get_addresses(), &[bound.ip()].into());
        assert_eq!(record.get_port(), 41023);
        assert_eq!(
            record.get_fullname(),
            "rpi-alpha12345._rpi-node._tcp.local."
        );
        assert_eq!(record.get_hostname(), "rpi-alpha12345.local.");
        for (key, value) in [
            ("protocol", PROTOCOL),
            ("version", VERSION.to_string().as_str()),
            ("node_id", &identity.node_id),
            ("owner_epoch", &identity.owner_epoch),
            ("path", DISCOVERY_PATH),
        ] {
            assert_eq!(record.get_property_val_str(key), Some(value));
        }
        assert!(
            service_info(
                &NodeIdentity {
                    owner_epoch: String::new(),
                    ..identity
                },
                bound
            )
            .is_err()
        );
    }

    #[test]
    fn wildcard_requires_the_startup_route_and_its_allowed_authority() {
        let bound = "0.0.0.0:32001".parse().unwrap();
        let route = Ipv4Addr::new(192, 168, 1, 8);
        let target = Some(SocketAddr::from((route, 32001)));
        let allowed = ["192.168.1.8:32001".into()];
        assert_eq!(endpoint(bound, Some(route), 32001, &allowed), target);
        assert_eq!(
            endpoint(bound, Some(route), 0, &["192.168.1.8:0".into()]),
            target
        );
        assert_eq!(
            endpoint(bound, Some(route), 32001, &["proxy.local:32001".into()]),
            None
        );
        assert_eq!(endpoint(bound, None, 32001, &allowed), None);
        assert_eq!(
            endpoint(bound, Some(Ipv4Addr::LOCALHOST), 32001, &allowed),
            None
        );
        for unsuitable in [
            "127.0.0.1:32001",
            "[::1]:32001",
            "[::]:32001",
            "[fe80::1]:32001",
            "192.168.1.8:0",
        ] {
            assert_eq!(
                endpoint(unsuitable.parse().unwrap(), Some(route), 32001, &allowed),
                None
            );
        }
        let v6 = "[fd00::1]:32001".parse().unwrap();
        assert_eq!(endpoint(v6, Some(route), 32001, &allowed), Some(v6));
    }
}
