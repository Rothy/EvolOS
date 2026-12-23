//! Who has which address in the network?

use alloc::{vec, vec::Vec};
use core::net::Ipv4Addr;
use smoltcp::wire::{
    ArpOperation, ArpPacket, ArpRepr, EthernetAddress, EthernetFrame, EthernetProtocol,
    EthernetRepr,
};

/// Asks who has an address.
pub fn question(own: EthernetAddress, own_ip: Ipv4Addr, wanted: Ipv4Addr) -> Vec<u8> {
    let question = ArpRepr::EthernetIpv4 {
        operation: ArpOperation::Request,
        source_hardware_addr: own,
        source_protocol_addr: own_ip,
        target_hardware_addr: EthernetAddress::BROADCAST,
        target_protocol_addr: wanted,
    };
    let header = EthernetRepr {
        src_addr: own,
        dst_addr: EthernetAddress::BROADCAST,
        ethertype: EthernetProtocol::Arp,
    };
    let mut data = vec![0; header.buffer_len() + question.buffer_len()];
    let mut frame = EthernetFrame::new_unchecked(&mut data);
    header.emit(&mut frame);
    question.emit(&mut ArpPacket::new_unchecked(frame.payload_mut()));
    data
}

/// The address whose owner answers with this frame.
pub fn answer(frame: &[u8]) -> Option<Ipv4Addr> {
    let frame = EthernetFrame::new_checked(frame).ok()?;
    if frame.ethertype() != EthernetProtocol::Arp {
        return None;
    }
    match ArpRepr::parse(&ArpPacket::new_checked(frame.payload()).ok()?).ok()? {
        ArpRepr::EthernetIpv4 {
            operation: ArpOperation::Reply,
            source_protocol_addr,
            ..
        } => Some(source_protocol_addr),
        _ => None,
    }
}
