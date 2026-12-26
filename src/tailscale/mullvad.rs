use crate::tailscale::types::{
    ActiveExitNode, ExitNodeInfo, MullvadCityGroup, MullvadCountryGroup, PeerInfo,
};
use std::collections::BTreeMap;

/// Converts a 2-letter ISO country code (e.g. "DE", "US") into a Unicode flag emoji.
pub fn country_flag(code: &str) -> String {
    let upper = code.trim().to_ascii_uppercase();
    if upper.len() != 2 || !upper.bytes().all(|b| b.is_ascii_alphabetic()) {
        return "🌐".to_string();
    }
    upper
        .bytes()
        .filter_map(|b| char::from_u32(0x1F1E6 + (b - b'A') as u32))
        .collect()
}

/// Returns true if a peer represents a Mullvad VPN exit node.
pub fn is_mullvad_peer(peer: &PeerInfo) -> bool {
    if peer.is_mullvad {
        return true;
    }
    if peer
        .tags
        .iter()
        .any(|t| t.eq_ignore_ascii_case("tag:mullvad-exit-node"))
    {
        return true;
    }
    peer.dns_name.ends_with(".mullvad.ts.net.") || peer.dns_name.ends_with(".mullvad.ts.net")
}

/// Partition exit-node-capable peers into personal exit nodes, grouped Mullvad countries/cities,
/// and the currently active exit node (if any).
pub fn build_exit_nodes(
    peers: &[PeerInfo],
    selected_exit_id: &str,
) -> (
    Option<ActiveExitNode>,
    Vec<ExitNodeInfo>,
    Vec<MullvadCountryGroup>,
) {
    let mut active_exit: Option<ActiveExitNode> = None;
    let mut personal: Vec<ExitNodeInfo> = Vec::new();

    // CountryCode -> (CountryName, CityCode -> (CityName, Vec<ExitNodeInfo>))
    let mut mullvad_map: BTreeMap<String, (String, BTreeMap<String, (String, Vec<ExitNodeInfo>)>)> =
        BTreeMap::new();

    for peer in peers {
        if !peer.exit_node_option && !peer.exit_node {
            continue;
        }
        let is_active = peer.exit_node
            || (!selected_exit_id.is_empty() && peer.stable_id == selected_exit_id);
        let is_mullvad = is_mullvad_peer(peer);

        let info = ExitNodeInfo {
            id: peer.stable_id.clone(),
            name: peer.display_name.clone(),
            dns_name: peer.dns_name.trim_end_matches('.').to_string(),
            ip: peer.ipv4.clone(),
            os: peer.os.clone(),
            online: peer.online,
            active: is_active,
            is_mullvad,
            country: peer.country.clone(),
            country_code: peer.country_code.clone(),
            city: peer.city.clone(),
            city_code: peer.city_code.clone(),
            priority: peer.priority,
        };

        if is_active {
            active_exit = Some(ActiveExitNode {
                id: peer.stable_id.clone(),
                name: if is_mullvad {
                    match (&peer.city, &peer.country) {
                        (Some(city), Some(country)) => format!("{city}, {country}"),
                        (_, Some(country)) => country.clone(),
                        _ => peer.display_name.clone(),
                    }
                } else {
                    peer.display_name.clone()
                },
                ip: peer.ipv4.clone(),
                is_mullvad,
                country: peer.country.clone(),
                country_code: peer.country_code.clone(),
                city: peer.city.clone(),
                online: peer.online,
            });
        }

        if is_mullvad {
            let cc = peer
                .country_code
                .clone()
                .unwrap_or_else(|| "XX".to_string())
                .to_ascii_uppercase();
            let country_name = peer
                .country
                .clone()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| cc.clone());
            let city_code = peer
                .city_code
                .clone()
                .unwrap_or_else(|| "UNK".to_string())
                .to_ascii_lowercase();
            let city_name = peer
                .city
                .clone()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| city_code.clone());

            let country_entry = mullvad_map
                .entry(cc)
                .or_insert_with(|| (country_name, BTreeMap::new()));
            let city_entry = country_entry
                .1
                .entry(city_code)
                .or_insert_with(|| (city_name, Vec::new()));
            city_entry.1.push(info);
        } else {
            personal.push(info);
        }
    }

    personal.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| b.online.cmp(&a.online))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    let mut mullvad_groups = Vec::with_capacity(mullvad_map.len());
    for (cc, (country_name, cities_map)) in mullvad_map {
        let mut cities = Vec::with_capacity(cities_map.len());
        let mut country_active = false;
        let mut total_servers = 0;

        for (city_code, (city_name, mut nodes)) in cities_map {
            // Highest priority online node first
            nodes.sort_by(|a, b| {
                b.online
                    .cmp(&a.online)
                    .then_with(|| b.priority.cmp(&a.priority))
                    .then_with(|| a.name.cmp(&b.name))
            });

            let city_active = nodes.iter().any(|n| n.active);
            if city_active {
                country_active = true;
            }
            let online_count = nodes.iter().filter(|n| n.online).count();
            total_servers += nodes.len();
            let best_node_id = nodes
                .first()
                .map(|n| n.id.clone())
                .unwrap_or_default();

            cities.push(MullvadCityGroup {
                city: city_name,
                city_code,
                country: country_name.clone(),
                country_code: cc.clone(),
                best_node_id,
                active: city_active,
                online_count,
                nodes,
            });
        }

        cities.sort_by(|a, b| a.city.to_lowercase().cmp(&b.city.to_lowercase()));
        let best_country_node_id = cities
            .iter()
            .flat_map(|c| c.nodes.iter())
            .max_by_key(|n| (n.online, n.priority))
            .map(|n| n.id.clone())
            .unwrap_or_default();

        mullvad_groups.push(MullvadCountryGroup {
            country: country_name,
            flag: country_flag(&cc),
            country_code: cc,
            active: country_active,
            best_node_id: best_country_node_id,
            server_count: total_servers,
            cities,
        });
    }

    mullvad_groups.sort_by(|a, b| a.country.to_lowercase().cmp(&b.country.to_lowercase()));

    (active_exit, personal, mullvad_groups)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn country_flag_works() {
        assert_eq!(country_flag("DE"), "🇩🇪");
        assert_eq!(country_flag("us"), "🇺🇸");
        assert_eq!(country_flag("invalid"), "🌐");
    }

    #[test]
    fn groups_mullvad_and_personal_exit_nodes() {
        let peers = vec![
            PeerInfo {
                stable_id: "home-exit".into(),
                display_name: "home-server".into(),
                ipv4: "100.64.0.10".into(),
                online: true,
                exit_node_option: true,
                ..Default::default()
            },
            PeerInfo {
                stable_id: "de-fra-001".into(),
                display_name: "de-fra-wg-001".into(),
                dns_name: "de-fra-wg-001.mullvad.ts.net.".into(),
                ipv4: "100.64.10.1".into(),
                online: true,
                exit_node_option: true,
                exit_node: true,
                is_mullvad: true,
                country: Some("Germany".into()),
                country_code: Some("DE".into()),
                city: Some("Frankfurt".into()),
                city_code: Some("fra".into()),
                priority: 100,
                ..Default::default()
            },
            PeerInfo {
                stable_id: "de-ber-001".into(),
                display_name: "de-ber-wg-001".into(),
                dns_name: "de-ber-wg-001.mullvad.ts.net.".into(),
                ipv4: "100.64.10.2".into(),
                online: true,
                exit_node_option: true,
                is_mullvad: true,
                country: Some("Germany".into()),
                country_code: Some("DE".into()),
                city: Some("Berlin".into()),
                city_code: Some("ber".into()),
                priority: 80,
                ..Default::default()
            },
        ];

        let (active, personal, mullvad) = build_exit_nodes(&peers, "de-fra-001");
        assert_eq!(personal.len(), 1);
        assert_eq!(personal[0].name, "home-server");
        assert_eq!(mullvad.len(), 1);
        assert_eq!(mullvad[0].country, "Germany");
        assert_eq!(mullvad[0].flag, "🇩🇪");
        assert_eq!(mullvad[0].cities.len(), 2);
        assert!(mullvad[0].active);
        let active = active.expect("active exit node");
        assert_eq!(active.name, "Frankfurt, Germany");
        assert!(active.is_mullvad);
    }
}
