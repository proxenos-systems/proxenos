// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Fuzz target `voucher_decode` (release-readiness T8.4): the input as a
//! Bearer token string, read by both decoders a relay runs before any
//! signature check. Neither panics; a token over the connect-token cap is
//! refused for length whatever it holds, and so is a bare voucher token over
//! the voucher-token cap; a token never decodes as BOTH a bare
//! voucher and a connect token (tag 1's wire types differ); and a decoded
//! connect token re-encodes to one that decodes to the same two artifacts.
//!
//! Seeds: the committed tokens — the PREMIUM and BASIC voucher tokens and the
//! composite connect token (`fuzz/corpus/voucher_decode/`).

#![no_main]

use libfuzzer_sys::fuzz_target;
use proxenos_mesh_cert::{
    CONNECT_TOKEN_MAX_LEN, ConnectTokenError, VOUCHER_TOKEN_MAX_LEN, VoucherError,
    decode_connect_token, decode_token, encode_connect_token,
};

fuzz_target!(|data: &[u8]| {
    let token = String::from_utf8_lossy(data);
    let bare = decode_token(&token);
    let connect = decode_connect_token(&token);
    if token.len() > CONNECT_TOKEN_MAX_LEN {
        assert_eq!(connect, Err(ConnectTokenError::TooLong));
    }
    if token.len() > VOUCHER_TOKEN_MAX_LEN {
        assert_eq!(bare, Err(VoucherError::Malformed));
    }
    assert!(
        !(bare.is_ok() && connect.is_ok()),
        "a token decoded as both a voucher and a connect token"
    );
    if let Ok((voucher, cert)) = connect {
        let again = encode_connect_token(&voucher, &cert)
            .expect("a decoded token's artifacts re-encode under the cap");
        assert_eq!(decode_connect_token(&again), Ok((voucher, cert)));
    }
});
