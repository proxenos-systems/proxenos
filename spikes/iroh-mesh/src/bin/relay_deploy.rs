//! relay-deploy — emits the endpoint config that disables all n0 defaults, for
//! the self-hosted relay path (H3a). Fleshed out with the local-relay + pcap
//! flow and the Hetzner artifacts at the H3 milestone; this stub prints the
//! N0-defaults-disabled preset shape so the config is reviewable now.

fn main() {
    println!("relay-deploy — self-hosted relay / zero-n0 endpoint config sketch\n");
    println!("Preset: Endpoint::builder(presets::Empty)  // NOT N0 — no n0 relay, no n0 DNS");
    println!("  .secret_key(<device key>)");
    println!("  .relay_mode(RelayMode::Custom(<self-hosted iroh-relay RelayMap>))");
    println!("  .address_lookup(<mdns | static | self-hosted iroh-dns-server>)");
    println!("  // crypto_provider set explicitly (Empty sets no default)\n");
    println!("H3a verification: pcap must show ZERO packets to any n0 endpoint");
    println!("(relay.iroh.network / *.iroh.link) while two peers still connect.");
}
