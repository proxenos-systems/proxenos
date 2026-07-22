// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The Hyper-V VSOCK service-GUID template and the canonical-`Guid` <-> Windows
//! `GUID`-fields conversion. Pure (no Windows types) so it tests in the normal
//! macOS/Linux gate; `hvsocket.rs` (Windows) maps the fields to/from
//! `windows_sys::core::GUID` over these helpers.

use proxenos_types::Guid;

/// The fixed tail (`Data2`/`Data3`/`Data4`) of the Hyper-V VSOCK service-GUID
/// template `<port>-facb-11e6-bd58-64006a7986d3`.
const VSOCK_TEMPLATE_DATA2: u16 = 0xfacb;
const VSOCK_TEMPLATE_DATA3: u16 = 0x11e6;
const VSOCK_TEMPLATE_DATA4: [u8; 8] = [0xbd, 0x58, 0x64, 0x00, 0x6a, 0x79, 0x86, 0xd3];

/// The HvSocket `ServiceId` for a vsock `port`, via the Hyper-V VSOCK template:
/// `Data1` is the port, the rest fixed. Mirrors the macOS 52000/52001/52002
/// control/egress/inference split — M12.2 wires only the control port (52000 ->
/// `0000cb20-facb-11e6-bd58-64006a7986d3`); egress/inference are confirm-before-build.
pub fn service_guid_for_port(port: u32) -> Guid {
    fields_to_guid(
        port,
        VSOCK_TEMPLATE_DATA2,
        VSOCK_TEMPLATE_DATA3,
        VSOCK_TEMPLATE_DATA4,
    )
}

/// Decompose a canonical [`Guid`] into Microsoft `GUID` fields
/// (`Data1`/`Data2`/`Data3`/`Data4`). `Data1`/`Data2`/`Data3` are read
/// **big-endian** from the canonical (string-order) bytes — never via
/// `from_ne_bytes`/`transmute`, which would be wrong on little-endian. `Data4` is
/// stored identically in both representations (no swap).
///
/// Consumed by the `cfg(windows)` `hvsocket.rs` adapter (to `windows_sys::core::GUID`)
/// and the cross-platform round-trip proptest; unused in a non-Windows non-test build.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn guid_to_fields(g: Guid) -> (u32, u16, u16, [u8; 8]) {
    let b = g.as_bytes();
    let data1 = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
    let data2 = u16::from_be_bytes([b[4], b[5]]);
    let data3 = u16::from_be_bytes([b[6], b[7]]);
    let mut data4 = [0u8; 8];
    data4.copy_from_slice(&b[8..16]);
    (data1, data2, data3, data4)
}

/// Compose Microsoft `GUID` fields back into a canonical [`Guid`]. The inverse of
/// [`guid_to_fields`]; round-trips to identity on any platform.
pub(crate) fn fields_to_guid(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Guid {
    let mut bytes = [0u8; 16];
    bytes[0..4].copy_from_slice(&data1.to_be_bytes());
    bytes[4..6].copy_from_slice(&data2.to_be_bytes());
    bytes[6..8].copy_from_slice(&data3.to_be_bytes());
    bytes[8..16].copy_from_slice(&data4);
    Guid::from_bytes(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::str::FromStr;

    // Port 52000's VSOCK-template service GUID — the fixed, human-checkable vector
    // (also the proxenos-types `Guid` test vector) that guards the byte order.
    const PORT_52000_GUID: &str = "0000cb20-facb-11e6-bd58-64006a7986d3";

    #[test]
    fn control_port_service_guid_matches_vector() {
        assert_eq!(service_guid_for_port(52000).to_string(), PORT_52000_GUID);
        // 0x0000cb20 == 52000: Data1 carries the port big-endian.
        assert_eq!(0x0000_cb20_u32, 52000);
    }

    #[test]
    fn egress_inference_ports_match_template() {
        assert_eq!(
            service_guid_for_port(52001).to_string(),
            "0000cb21-facb-11e6-bd58-64006a7986d3"
        );
        assert_eq!(
            service_guid_for_port(52002).to_string(),
            "0000cb22-facb-11e6-bd58-64006a7986d3"
        );
    }

    #[test]
    fn plan9_port_service_guid_matches_vector() {
        // Port 564 (0x234) — the vp9fs Plan9 share plane (byzantion/9.7).
        assert_eq!(
            service_guid_for_port(564).to_string(),
            "00000234-facb-11e6-bd58-64006a7986d3"
        );
    }

    #[test]
    fn fields_decompose_known_vector() {
        let g = Guid::from_str(PORT_52000_GUID).unwrap();
        let (d1, d2, d3, d4) = guid_to_fields(g);
        assert_eq!(d1, 52000);
        assert_eq!(d2, 0xfacb);
        assert_eq!(d3, 0x11e6);
        assert_eq!(d4, [0xbd, 0x58, 0x64, 0x00, 0x6a, 0x79, 0x86, 0xd3]);
        // ...and recompose to the same Guid.
        assert_eq!(fields_to_guid(d1, d2, d3, d4), g);
    }

    proptest! {
        // The endianness guard: Guid -> Windows GUID fields -> Guid is identity on
        // any platform (this is the one real trap when bridging a Windows `GUID`).
        #[test]
        fn guid_field_round_trip_is_identity(bytes: [u8; 16]) {
            let g = Guid::from_bytes(bytes);
            let (d1, d2, d3, d4) = guid_to_fields(g);
            prop_assert_eq!(fields_to_guid(d1, d2, d3, d4), g);
        }
    }
}
