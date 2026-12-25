use std::net::IpAddr;

use anyhow::Result;
use iroh::address_lookup::{AddressLookup, EndpointData, EndpointInfo, Error as LookupError, Item};
use iroh::{EndpointId, TransportAddr};
use n0_future::StreamExt;
use n0_future::boxed::BoxStream;

/// Lets only addresses of the local network through. Anybody on it can announce any
/// address for a contact.
#[derive(Debug)]
pub(super) struct LocalOnly<L>(pub(super) L);

impl<L: AddressLookup> AddressLookup for LocalOnly<L> {
    fn publish(&self, data: &EndpointData) {
        self.0.publish(&local_part(data));
    }

    fn resolve(&self, id: EndpointId) -> Option<BoxStream<Result<Item, LookupError>>> {
        let found = self.0.resolve(id)?;
        let local = found.map(|item| {
            let item = item?;
            let info = EndpointInfo::from_parts(item.endpoint_id(), local_part(&item));
            Ok(Item::new(info, item.provenance(), item.last_updated()))
        });
        Some(local.boxed())
    }
}

fn local_part(data: &EndpointData) -> EndpointData {
    let local = data.addrs().filter(|addr| match addr {
        TransportAddr::Ip(addr) => is_local(addr.ip()),
        _ => false,
    });
    let mut local: EndpointData = local.cloned().collect();
    local.set_user_data(data.user_data().cloned());
    local
}

fn is_local(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        // 100.64.0.0/10 is what VPNs between own devices use.
        IpAddr::V4(ip) => {
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || matches!(ip.octets(), [100, 64..=127, ..])
        }
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unicast_link_local() || ip.is_unique_local(),
    }
}

#[cfg(test)]
mod tests;
