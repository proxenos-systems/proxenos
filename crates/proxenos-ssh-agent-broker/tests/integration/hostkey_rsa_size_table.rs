// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The RSA host-key sizes this broker vouches for: 2048 to 4096 bits, counted
//! in whole bytes. `ssh-key` 0.7 and `rsa` 0.10 verify 1024 to 8192, so the
//! window is the broker's own (`HostKey::verify`). Every row holds a real
//! `rsa-sha2-512` signature by a throwaway key over [`MESSAGE`], so an
//! out-of-window row is refused for its size and for nothing else.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use proxenos_ssh_agent_broker::hostkey::{HostKey, HostKeyAlgorithm, VerifyError};
use proxenos_ssh_agent_broker::session_bind::BindRefusal;
use proxenos_ssh_agent_broker::wire::Writer;

const MESSAGE: &[u8] = b"a session id for the RSA size table";

struct Row {
    bits: u32,
    want: Result<(), VerifyError>,
    /// The key blob, as in a `.pub` file.
    public: &'static str,
    /// The PKCS#1 v1.5 signature with SHA-512.
    signature: &'static str,
}

const ROWS: [Row; 5] = [
    // 2040 bits: one byte below the window.
    Row {
        bits: 2040,
        want: Err(VerifyError::UnsupportedSignatureAlgorithm),
        public: "AAAAB3NzaC1yc2EAAAADAQABAAABAADvOI1hGG90Sady/BAnQGYYNZb09qEdHyClf1gTpnTz1KIVgbPg1MWN\
         /nsPzG+cxg8f/dmswgIcsV6JLUPmHWCQzSTMN1oh0EPH4EDMdckRIelOOODYCi688QwiRrn31eD8v4NuxFdb\
         ZSRBAXG0kHruWR9b1Y3uHjE1Rofeb3qnZKEd/deQfK5xr7Wjo9rBny6clzOzkX6//iIWWD6Zq1Cr7KRQhJ14\
         xxGX/ERhzcnJfVJMGrPvNai2SQPra/pDCNVPj6zSyQI2gsqZFHHkJLubd2sCKX7yDZzjIrgeeIJ9sQJ6Qp11\
         iFc994W+I/RrEzFrTJzyI/H/vfbDqpKuros=",
        signature: "2lraeJBSF+VeAJdr6sojq9XU9XywpAfl+v435cA/6EOYHq46xzOHNxjw5g5qFiwqvW99ztm9sF6qNs+VWx2Q\
         Fv6frwYCm/JhZsx9QmrzG+59cRaITvq9Rb0MUK88zdcB4Auex1KGAuRMXbif4dqFM7bDwFjS2Q7NmXuRMo4e\
         PWf8fDCiuaZISF/j0UnYcdLnaCNiyHgzUSvVisrPlvxpAkKZrZxL7gJL4sw7e6D/+kp7TD8yZmxPb1jvLkrQ\
         X/sTGO97LWQyJ+nes82LW0KEVAVeJha/vfuyyDnm6Jtt2O6YtILpqQPSUbjcBsVVK0N9w9Yt0oB0diefVqEw\
         AoJJ",
    },
    // 2047 bits: the size counts whole bytes, so this one is in.
    Row {
        bits: 2047,
        want: Ok(()),
        public: "AAAAB3NzaC1yc2EAAAADAQABAAABAFVG+poNJiWSxZkVrU+zN2rBtkStS9IWBt0g0xpU1D3YYPB8j01b4R5Z\
         QUXAc7Zxzwb0EcXh1Qy2SACeaSTVTJV9KO+vAPnzTxPSHzkjKPM1cg4yx7K5bo0+1SxJCAizT1u6h4lliCFj\
         DJR+ujKURUPpy9T0ogI0ghPgF1cMb3+lY/8rWE0HxTwvMOy7PcQNQODF/RBwUhuIPyAVlehQ07oeHHdYvWpa\
         j6XivkIvQRaa+n0wNIjCTttPezTgoLJHtQkqpU5Vqle3Nff2qWM8tJxvlipYdWQS2Un81c6zP+YW70aR2fV+\
         WsgtQOKZZqXmw5+JwYWA5zBp7NeUal1JgXE=",
        signature: "JgZS0heLYBfRlj2mtPf/+sXEqI9Yif/jq0vwnOHWBN5lAZP3pZgIXPOs/DHzqRP6Ke7X87nHJWlUyWiD3RX8\
         u9+6f8ls05FsxBVtLluR7dmqYUbv2c5ud9p5TXJqXCQj7FKWXDjTdkQflYU95gVHIgxm+NWPsXnuy22FyC0P\
         zqH/XBAkZmZ29Z8R/OjiUP8A0/SWgFCwgavoWh2TFyRHQIuT9NUDOk32Ke69PEVerOzC2if68aMGTtwprDD6\
         dXr/cnxA8uICfqtpP0frmteCmI0V/UW/zM/qX09cL7a5iPUrivU269W5pAH3G1C17OiG1Pa4Z9SsidUfJerT\
         JLnzgA==",
    },
    // 2048 bits: the lower end.
    Row {
        bits: 2048,
        want: Ok(()),
        public: "AAAAB3NzaC1yc2EAAAADAQABAAABAQDJ2WMP60qDnJba/knkmHuEsVtJalS4buBr9uhWx8j5dtGYajKp7V/g\
         wSl+vx1jFiCLIWUoSVFDEwYsFCLWEYc+H8argG9UjglGi+43T124zuzQXS8zsYrkNAIIqIg8AkC9m4jaTz/9\
         Y+dBPA+yGFkpa9QWeT6UXcfBAEj+kDDbSiubeqAXOc2nO44hCtVWqOOsnDYBXW11A7fHRe+hs0Jrq3jzzc2+\
         klKueuE/ky+6eo5XbzAxXOX1g+1bO5DmfFyfnGPl/hP8dJ8sPZnEkN2S0bWc6EgAVG9j3lE9jnmW6sYAS4YF\
         VBayryz9Bisjuh6PYtVkD11FR4nKWl+ljrH9",
        signature: "S7NmWmUh+5ZOFEBvkwZJ9sxDpai/RJ3E+yYcbsjKtcFpV/Y/NhUfuso/Ule57mPKF/yJx2GDbjEzfGIeY68c\
         c/vyuyJ1mpoCBnZNI1KWHCbQovn4l6vueSr8TVBEKUwEb6GfARC4ufYbpjtF93WqZqPyckO+vFfaEPw2bmqi\
         Av2ZIGmtotcf+58hRYC4Kg+Ipb2QF0Bhc1afINeFyor7p8j+/tYkFFpY7dWQU8mD7Bo+Jq3Tr79LCRYpoZZq\
         raXLKpymR6zG9ywYqivcNswg4VYKRuUebzfQSnC05FOiDojPKyFfjDWoV3I6u+/kWzmsPJ6WQ4uvEuZM72QC\
         kONUiA==",
    },
    // 4096 bits: the upper end.
    Row {
        bits: 4096,
        want: Ok(()),
        public: "AAAAB3NzaC1yc2EAAAADAQABAAACAQCzp65bbGevoe0F0Lnx9f6dFNfBuaZT2lqqZIBA+ghUVFStXHZEJHti\
         xy9UlRu/8v59UWLniWRfDzcA8RUGG5tgQWrO+AjXejrb9pw0YLcSTkCLjb9WcUn/bDHZU2cZ4eEs2R8EyACo\
         uN5XKaH/SmYYUNizq/Mss8Hazt8gQAjRuvl7V4Z+esKoFcXarAmsHdzTMaEE97E4AduU4e8lO7bdZ3R6NAFK\
         +3FP6beKe6eXm+KM5LqX+8CansGeA5GpKgr7U6zKeGG5datIP/AEFNAoDomz4jrrFo2wkmqV0kHYhP+A7wma\
         OxXOMLw8T67s1lVCdAaM6z2Agvu/SPyj6dq4wWPXpJYfEzgfEQ1L1ygQ1qM+CQDoGAWiqCrjj8TY8g5yXtcf\
         n6Rk3agBntTNYUYs/vjL724IckwtJFVWlS3UnM9jBHkXWZ8HXrnNCcgprkL4yBxXXrZDAzjbrI0GyQtl5WXl\
         EQ5LucCgc4IVSa/vV155XTB3Wdm+9PceEkz+YWN9Y7CwZXPebgi+6y6jka8aHf26ehpV2FqqSQ3Q/SoEzvMJ\
         GGnDGpHuu3jL07v943Pfzq7oTnzERAohDlpHeYH5XBV9Tpl3nC+TN4CrEuND0wFX8h7FP58fSJtdctyeqcPm\
         P1fP3mkGnbFrs22sngEUWjiRfxzLi382zg5UjbOCsw==",
        signature: "aTqN8wo8M7qUBKCGWTQDGRuP/L8A5W56VzeQuhOOQRmYux+rpdORW0/MBi74cJehneY8w/0CTZWZEicC1yBl\
         BD1/4adRfrSNi1GwU3Aw8T89XRdytIOKeIWtX84UY3dMaCs2yEti4fDoONzc8ezVApT9ofyx4yuFyU09RIy9\
         598vvohO7wDijY10mRBBqsdsaQzf8sCI3AaVlNnqXSjF9eRuzUvcse9OWb0MQM6m5igYwKSE4LrdJah7HA81\
         /87mWIRg4a6t0RDtcJWI3qlPYdU4diV3itAa+wU19mxzgXJHOaJw7x2/+LHLURgHhKzlR6lgwKcBZnZoSRwN\
         DcPTGekJ+369+Dyjgr/lQel3qoYDodVTF3l40dwbQOEoN2ErFPUC/YRHYDOVJRR4RriqIZunv3DMoSqFbEJw\
         e3TyY6cbla4oZxvaUdOKE5krk5UFU+eX96bVNHKD0YlXX6yFtrwyZ0s14Ia0ftuIPIF45Qb1KW03ozcvzTWD\
         xwuNdaSvkomHMNwW49BYgcJBrNgUVRwRyOkmULrl3PZDAY6NsBlxVbEA1j8rO3/4aZ9txPMccpKAiZWuktIx\
         aKYDkhWCarWp/gPKhg07TTHj8XQcNrpAMoKzrQL/yAv9q+0DLKtqbBjw7ssjoJzEbH3Ihypok2W8RL4ucEEF\
         05VWJqj6QJc=",
    },
    // 4097 bits: one bit above the window.
    Row {
        bits: 4097,
        want: Err(VerifyError::UnsupportedSignatureAlgorithm),
        public: "AAAAB3NzaC1yc2EAAAADAQABAAACAQGxMlWmQzZoNBhvk1oy2JNSkb855rSt9grWpNVrkRX1qar6OEjIiWFm\
         GS71qVX5L5GtParGnswg/7rLw+Z6jjJG/3hdioRGre8r2Psxl0MZjmT7wNYLqkqmnp6XcEaojcBDQm+iZv1z\
         cSXY9q9XUr4jhB58VHRBHhCSBkpbdJGcU8+Q+eAg5TUdby5QYRnoQI5vFgFcuX2RFLNnF8EnXQSig1DeUsCL\
         d6mZwg/7dL2FBAZzMWF723lsJ3Y9gakGgD09sqKFEQCJNEB4F29SeZUPT7sFpDZjZTuAvGDuDGOYtEt+lBUG\
         ePwuHXLYrH++gQheH/E84a3/J4O1Msm2od82l5v0gMgFISc7SNEoyjgE+rsbB4yhalUeVpsQyuAAZwQ0IWic\
         PR53J6DnUJHTerVS9LjKYdNBgNrtsGkZ9Zl6zaN8xLl+b8tz/3oJww5n99Lyxy//Mr2YsLHffT1/fk1qYFmw\
         2EsmHSQcdaJI00iZbs49pSt9gTxbYrdKK3Sv7ZUWAV/AowUtl0SavoukIwJXpHtz1xmHMTzFKUoC6HMx5KIL\
         6xaBOtY9aP8u5mS0c7aj6V9fIz+JXLUvb5J0l3AKqWWjUwT6Hemr6RGTLmRR//ELsZ+dGChiDjA47liCK4KI\
         gykebn4PKYkTAtTqPyUzij/cMTZKu+LtQEpD7wAy7w==",
        signature: "AFAhP6s+sGukjI1D7LK9ISdh3A/4GXm973qgOy7uvjXT3bJrVsHWaeed/yl67wD8bE4Tirf1243yEYWYqYl/\
         Kgi3JGov8IXCZ4ngBcDVmZRRf3ksrZcWg/ucj4s6mQfCKIt/kqEG3UfmBXibsiu/4dlnqgjvKog11pl4BERB\
         6Ozvut25+K7WA6lFyqqEcgBdSHihtAGqnO3aOvdk3dmV10dL3/HUrXS174DNTMoHAw1RpVAO7b7E7wK7AM/K\
         Ulk7x24U9lB10my0TlxDx5/sLG6NUGS1uG386/nAT2eLyz9uHE7zX7HMzzoXsmitOTzFEgJPp7Gyr9qVdo4o\
         Ia6arG9XAOoBAvm5hQzdw4Kuh42k5MBWIYnSXxfYofk/QkLig1jkpFa1EyXqszcf/037kHZOsXPlOPVVBV/c\
         hf9GKZKINSdTVJnDVp4dhXJprgyas8S9brYU/qfF2bckxIEC5zM2IjGdC0rFD5CsEYDzrgL2bD2ELjInGGV+\
         gbfWpUShkM2LsG88REhzs6tZJQHWaA0VkBl2yVTGYTZnehHNgF23V/A3p22IzxE/krCMlRU82JIFH1r+xIr/\
         K51Hdn34Gfvj9oBYIbdbo8sn400UTO463Fn93uWp2dph7maIg/Yk5fi39kRLsa3G1WvYrk9+NRpjuTeO/JHr\
         W6tTTeYRy6Q/",
    },
];

/// The table's 2048-bit key as a host-key blob: a real RSA key for the tables
/// that need one, since `generators` makes none.
pub(crate) fn rsa_2048_blob() -> Vec<u8> {
    let row = ROWS.into_iter().find(|row| row.bits == 2048).unwrap();
    STANDARD.decode(row.public).expect("base64")
}

impl Row {
    fn key(&self) -> HostKey {
        let blob = STANDARD.decode(self.public).expect("base64");
        // The size is judged at the signature, not here: up to 16384 bits
        // `ssh-key` parses a key, and it has a fingerprint.
        let key = HostKey::parse(&blob).expect("a key of up to 16384 bits parses");
        assert_eq!(key.algorithm(), HostKeyAlgorithm::Rsa);
        key
    }

    fn signature_blob(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.put_string(b"rsa-sha2-512");
        w.put_string(&STANDARD.decode(self.signature).expect("base64"));
        w.into_bytes()
    }
}

#[test]
fn an_rsa_host_key_verifies_only_from_2048_to_4096_bits() {
    for row in ROWS {
        assert_eq!(
            row.key().verify(&row.signature_blob(), MESSAGE),
            row.want,
            "{} bits",
            row.bits
        );
    }
}

/// Outside the window the broker has not judged the signature, so the audit
/// row says "cannot check", also for a signature that is wrong; inside it a
/// wrong one says "does not verify".
#[test]
fn an_rsa_host_key_outside_the_window_is_cannot_check_never_does_not_verify() {
    for row in ROWS {
        let got = row.key().verify(&row.signature_blob(), b"another session");
        let want = row.want.and(Err(VerifyError::Invalid));
        assert_eq!(got, want, "{} bits", row.bits);
        let name = match row.want {
            Ok(()) => "bind_signature_invalid",
            Err(_) => "bind_signature_unsupported",
        };
        assert_eq!(
            BindRefusal::Signature(got.unwrap_err()).as_str(),
            name,
            "{} bits",
            row.bits
        );
    }
}
