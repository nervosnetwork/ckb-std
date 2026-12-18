#![cfg(feature = "ckb-types")]

use ckb_std::{
    ckb_types::{
        packed::{Header, RawHeader},
        prelude::*,
    },
    dynamic_loading::{CKBDLContext, Error},
    error::SysError,
    high_level::{decode_hex, encode_hex},
    since::Since,
};
use core::ffi::CStr;

fn header_with_timestamp(timestamp_ms: u64) -> Header {
    let raw = RawHeader::new_builder().timestamp(timestamp_ms).build();
    Header::new_builder().raw(raw).build()
}

#[test]
fn timestamp_range_is_limited_by_millisecond_precision() {
    let max_seconds = u64::MAX / 1000;
    for absolute in [false, true] {
        let last = Since::from_timestamp(max_seconds, absolute).unwrap();
        assert_eq!(
            last.extract_lock_value().unwrap().timestamp(),
            Some(max_seconds * 1000)
        );
        assert!(Since::from_timestamp(max_seconds - 1, absolute).unwrap() < last);
        assert_eq!(Since::from_timestamp(max_seconds + 1, absolute), None);
    }
}

#[test]
fn overflowing_raw_timestamps_cannot_be_decoded_or_compared() {
    for absolute in [false, true] {
        let last = Since::from_timestamp(u64::MAX / 1000, absolute).unwrap();
        let overflow = Since::new(last.as_u64() + 1);
        assert!(overflow.extract_lock_value().is_none());
        assert_eq!(overflow.partial_cmp(&last), None);
        assert_eq!(last.partial_cmp(&overflow), None);
    }
}

#[test]
fn relative_timestamp_rounds_up_to_whole_seconds() {
    let delay = Since::from_timestamp(2, false).unwrap();
    for (base_ms, expected_ms) in [(10_000, 12_000), (10_001, 13_000), (10_999, 13_000)] {
        let absolute = delay
            .to_absolute_value(header_with_timestamp(base_ms))
            .unwrap();
        assert!(absolute.is_absolute());
        assert_eq!(
            absolute.extract_lock_value().unwrap().timestamp(),
            Some(expected_ms)
        );
    }
}

#[test]
fn relative_timestamp_rejects_overflow_during_addition_or_rounding() {
    let delay = Since::from_timestamp(2, false).unwrap();
    for base_ms in [u64::MAX, u64::MAX - 2_000] {
        assert_eq!(
            delay.to_absolute_value(header_with_timestamp(base_ms)),
            None
        );
    }
}

#[test]
fn hex_accepts_empty_mixed_case_and_all_byte_values() {
    assert_eq!(decode_hex(c"").unwrap(), []);
    assert_eq!(decode_hex(c"00aAfF19").unwrap(), [0, 0xaa, 0xff, 0x19]);
    let bytes: Vec<u8> = (0..=255).collect();
    assert_eq!(decode_hex(&encode_hex(&bytes)).unwrap(), bytes);
}

#[test]
fn hex_rejects_malformed_input_without_panicking() {
    for bytes in [
        b"\xff\xff\0".as_slice(),
        "€0\0".as_bytes(),
        b"0\0",
        b"0g\0",
        b"+1\0",
        b" 1\0",
    ] {
        let input = CStr::from_bytes_with_nul(bytes).unwrap();
        assert_eq!(decode_hex(input), Err(SysError::Encoding));
    }
}

#[test]
#[allow(deprecated)]
fn legacy_loader_rejects_invalid_ranges_before_syscalls() {
    let mut context = unsafe { CKBDLContext::<[u8; 8192]>::new() };
    for (offset, size) in [
        (8192, 4096),
        (0, 12288),
        (4096, 8192),
        (usize::MAX - 4095, 4096),
    ] {
        assert_eq!(
            context.load_with_offset(&[0; 32], offset, size).err(),
            Some(Error::ContextFailure)
        );
    }
    assert_eq!(
        context.load_with_offset(&[0; 32], 0, 4097).err(),
        Some(Error::InvalidAlign)
    );
}
