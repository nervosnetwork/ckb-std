#![cfg(feature = "ckb-types")]

use ckb_std::{
    ckb_types::{
        packed::{Header, RawHeader},
        prelude::*,
    },
    dynamic_loading::{CKBDLContext, Error},
    error::SysError,
    high_level::{decode_hex, encode_hex},
    since::{EpochNumberWithFraction, Since},
};
use core::{cmp::Ordering, ffi::CStr};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

fn header_with_timestamp(timestamp_ms: u64) -> Header {
    let raw = RawHeader::new_builder().timestamp(timestamp_ms).build();
    Header::new_builder().raw(raw).build()
}

fn header_with_fields(number: u64, epoch: u64, timestamp_ms: u64) -> Header {
    let raw = RawHeader::new_builder()
        .number(number)
        .epoch(epoch)
        .timestamp(timestamp_ms)
        .build();
    Header::new_builder().raw(raw).build()
}

fn epoch_hash(epoch: EpochNumberWithFraction) -> u64 {
    let mut hasher = DefaultHasher::new();
    epoch.hash(&mut hasher);
    hasher.finish()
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
fn default_epoch_is_zero_with_length_one() {
    let default = EpochNumberWithFraction::default();
    assert_eq!(
        (default.number(), default.index(), default.length()),
        (0, 0, 1)
    );
    assert_eq!(
        default.full_value(),
        EpochNumberWithFraction::new(0, 0, 1).full_value()
    );
}

#[test]
fn epoch_addition_normalizes_zero_length_values() {
    let one = EpochNumberWithFraction::new(1, 0, 1);
    assert_eq!(
        EpochNumberWithFraction::default() + one,
        Some(EpochNumberWithFraction::new(1, 0, 1))
    );

    let zero_length = EpochNumberWithFraction::new_unchecked(1, 0, 0);
    let zero_length_with_index = EpochNumberWithFraction::new_unchecked(1, 5, 0);
    let expected = Some(EpochNumberWithFraction::new(2, 0, 1));
    assert_eq!(zero_length + one, expected);
    assert_eq!(zero_length_with_index + one, expected);
    assert_eq!(zero_length + zero_length, expected);
}

#[test]
fn epoch_equality_ordering_and_hashing_agree_on_fractions() {
    let half = EpochNumberWithFraction::new(3, 1, 2);
    let two_quarters = EpochNumberWithFraction::new(3, 2, 4);
    assert_ne!(half.full_value(), two_quarters.full_value());
    assert_eq!(half, two_quarters);
    assert_eq!(half.partial_cmp(&two_quarters), Some(Ordering::Equal));
    assert_eq!(epoch_hash(half), epoch_hash(two_quarters));

    let third = EpochNumberWithFraction::new(3, 1, 3);
    assert_ne!(half, third);
    assert_eq!(half.partial_cmp(&third), Some(Ordering::Greater));
    assert_eq!(third.partial_cmp(&half), Some(Ordering::Less));
    assert_ne!(epoch_hash(half), epoch_hash(third));

    let whole = EpochNumberWithFraction::new(3, 0, 1);
    let whole_different_length = EpochNumberWithFraction::new(3, 0, 4);
    let whole_zero_length = EpochNumberWithFraction::new_unchecked(3, 0, 0);
    for other in [whole_different_length, whole_zero_length] {
        assert_eq!(whole, other);
        assert_eq!(whole.partial_cmp(&other), Some(Ordering::Equal));
        assert_eq!(epoch_hash(whole), epoch_hash(other));
    }
}

#[test]
fn since_equality_matches_epoch_fraction_comparison() {
    let half = EpochNumberWithFraction::new(3, 1, 2);
    let two_quarters = EpochNumberWithFraction::new(3, 2, 4);
    let a = Since::from_epoch(half, true);
    let b = Since::from_epoch(two_quarters, true);
    assert_ne!(a.as_u64(), b.as_u64());
    assert_eq!(a, b);
    assert_eq!(a.partial_cmp(&b), Some(Ordering::Equal));

    let third = Since::from_epoch(EpochNumberWithFraction::new(3, 1, 3), true);
    assert_ne!(a, third);
    assert_eq!(a.partial_cmp(&third), Some(Ordering::Greater));

    let relative = Since::from_epoch(half, false);
    assert_ne!(a, relative);
    assert_eq!(a.partial_cmp(&relative), None);

    let whole_a = Since::from_epoch(EpochNumberWithFraction::new(3, 0, 1), true);
    let whole_b = Since::from_epoch(EpochNumberWithFraction::new(3, 0, 4), true);
    assert_eq!(whole_a, whole_b);
    assert_eq!(whole_a.partial_cmp(&whole_b), Some(Ordering::Equal));
}

#[test]
fn to_absolute_value_returns_absolute_values_unchanged() {
    let base = header_with_fields(
        50,
        EpochNumberWithFraction::new(5, 1, 2).full_value(),
        10_000,
    );
    let absolute_values = [
        Since::from_block_number(4, true).unwrap(),
        Since::from_timestamp(4, true).unwrap(),
        Since::from_epoch(EpochNumberWithFraction::new(4, 1, 2), true),
    ];
    for value in absolute_values {
        assert!(value.is_absolute());
        assert_eq!(value.to_absolute_value(base.clone()), Some(value));
    }

    let relative_block = Since::from_block_number(4, false).unwrap();
    let absolute_block = relative_block.to_absolute_value(base).unwrap();
    assert!(absolute_block.is_absolute());
    assert_eq!(
        absolute_block.extract_lock_value().unwrap().block_number(),
        Some(54)
    );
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
